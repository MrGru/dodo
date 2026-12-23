//! The Containers page: the round-1 deliverable, in the redesign's shape.
//!
//! Owns the engine handle, the [`ContainersState`] store and the search input,
//! and is the only place that starts a Docker call — always on the background
//! executor, never on the UI thread. The list load fills every column but one
//! at once; the CPU / Mem column trickles in per running row afterwards
//! ([`ContainersView::start_cpu_sweep`]), one stats read per row giving both
//! figures.
//!
//! # The drawer
//!
//! The row the user picks — a click anywhere on it, the arrow keys, `enter`, or
//! the context menu's Inspect / View Logs — is shown in the **drawer** down the
//! right of the table: a [`DetailView`] with Logs, Inspect and Env tabs, built
//! the first time it is needed and then re-pointed at each new pick, so the tab
//! a user chose sticks while they move down the list. It replaces the modal
//! dialog this page used to open, which is why it is not one: a drawer beside
//! the list is meant to be left open while the list is used. Below
//! [`STACK_BELOW`] of window width there is no room beside the table, so the
//! drawer moves under it instead — the template's narrow layout — and waits
//! for a pick: the row highlighted by the first load opens it only where it
//! costs the table nothing.
//!
//! There is no empty drawer. With no engine, no container, or its container
//! gone, the table has the whole pane.
//!
//! # The toolbar
//!
//! The page draws no toolbar of its own. [`ContainersView::toolbar_leading`]
//! (the All / Running / Stopped segment) and
//! [`ContainersView::toolbar_controls`] (search, Refresh, Filter, Create) are
//! drawn by `DockerView` in its one toolbar row, beside the page switcher.

use std::sync::Arc;

use dodo_ui::{
    dot_tag, faint, ghost, ghost_small, pane_header, pane_title, scaled, search_field, segmented,
    table_header, tag,
};
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, div, px, relative,
};

use crate::app_icon::AppIcon;
use crate::components::skeleton::loading_skeleton;
use crate::components::states::{empty_state, error_state};
use crate::i18n::{Language, LanguageExt, docker, shared, t};
use crate::models::container::Container;
use crate::models::engine::EngineInfo;
use crate::models::port::format_ports;
use crate::models::size::format_size;
use crate::models::status::ContainerStatus;
use crate::models::time::RelativeTime;
use crate::services::{DockerEngine, DockerError, default_engine};
use crate::state::containers::{ContainersState, LoadStatus};
use crate::state::detail::DetailTab;
use crate::state::filters::{FILTERABLE_STATUSES, RunFilter};
use crate::state::focus::{FocusMove, next_focus};
use crate::state::grouping::{ContainerGroup, GroupKey, GroupStatus};
use crate::views::detail::{DetailRequest, DetailView};
use crate::views::widgets::{
    action_button, coming_soon_button, data_cell, header_cell, now_unix, table_row,
};
use crate::{
    DockerContextDelete, DockerContextInspect, DockerContextLogs, DockerContextRestart,
    DockerContextStart, DockerContextStats, DockerContextStop, DockerContextTerminal,
    DockerMoveDown, DockerMoveUp, DockerOpenDetail, DockerRefreshList, DockerToggleSelect,
    KEY_CONTEXT, POLL_INTERVAL,
};

/// Fixed column widths shared by the header and every row so they line up. Name,
/// Image and Ports take the remaining width as flex columns and truncate.
const SELECT_W: Pixels = px(28.);
const STATUS_W: Pixels = px(100.);
/// The CPU spark bar plus "12% · 184 MB".
const USAGE_W: Pixels = px(168.);
const STARTED_W: Pixels = px(96.);
/// The labelled Start-or-Stop toggle, then Restart and Delete as icons.
/// Inspect and View Logs are the drawer's tabs, reached by picking the row.
const ACTIONS_W: Pixels = px(126.);
const SEARCH_W: Pixels = px(190.);
/// The table's minimum width. Below it the table scrolls horizontally rather
/// than crushing the flex columns (Name, Image, Ports) to nothing — so at a
/// narrow window Name stays readable and the row is scrolled to reach Actions.
const TABLE_MIN_W: Pixels = px(848.);
/// The CPU spark bar's track.
const SPARK_W: Pixels = px(58.);
const SPARK_H: Pixels = px(5.);
/// The drawer's width beside the table, and its height when stacked under it:
/// at most half of what the two share.
const DRAWER_W: Pixels = px(340.);
const DRAWER_STACKED_H: Pixels = px(260.);
/// Below this window width the drawer goes under the table rather than beside
/// it — the template's own breakpoint, measured on the window because that is
/// what the user resizes.
const STACK_BELOW: Pixels = px(960.);

/// Which lifecycle call a per-row button triggers.
#[derive(Clone, Copy)]
enum Lifecycle {
    Start,
    Stop,
    Restart,
    Remove,
}

pub struct ContainersView {
    engine: Arc<dyn DockerEngine>,
    state: ContainersState,
    search: Entity<InputState>,
    /// The in-flight list load; held so a new refresh replaces (cancels) the old.
    load_task: Option<Task<()>>,
    /// The in-flight per-row CPU sweep, cancelled the same way on refresh.
    cpu_task: Option<Task<()>>,
    /// The background auto-refresh loop, present only while this is the active,
    /// visible page. Dropping it (via [`Self::set_polling`]) stops polling.
    poll_task: Option<Task<()>>,
    /// The list's own focus handle: the key-binding context ([`KEY_CONTEXT`]) and
    /// the arrow/space/refresh actions hang off this, so navigation is scoped to
    /// the Docker page and does not leak into other tools.
    focus_handle: FocusHandle,
    /// The keyboard-highlighted row (a container id), moved by arrow keys and
    /// toggled by space/x. `None` until the first arrow press.
    focused: Option<String>,
    /// The row a right-click opened the context menu on; the menu's lifecycle
    /// actions read this. Set on right mouse-down, before the menu builds.
    context_target: Option<String>,
    /// Set when the page becomes active so `render` moves focus to the list once,
    /// letting keyboard navigation work without a click first.
    needs_focus: bool,
    /// Whether the first load has been kicked off; makes [`Self::ensure_loaded`]
    /// idempotent so returning to the page preserves its rows.
    loaded_once: bool,
    /// The language the search placeholder was built for; see [`Self::sync_language`].
    language: Language,
    /// The drawer's content, built the first time a row is picked and re-pointed
    /// at every pick after; see the module doc.
    drawer: Option<Entity<DetailView>>,
    /// Whether the user wants the drawer: picking a row says yes and its close
    /// button no. Until either, it shows where it fits beside the table — see
    /// [`Self::drawer_wanted`].
    drawer_open: Option<bool>,
    /// The connected engine and its version, asked once per load until known.
    engine_info: Option<EngineInfo>,
}

impl ContainersView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = t(docker::Text::SearchPlaceholder, cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));

        // Instant, case-insensitive filtering: every keystroke updates the query.
        cx.subscribe(&search, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.state.set_query(state.read(cx).value().to_string());
                cx.notify();
            }
        })
        .detach();

        Self {
            engine: default_engine(),
            state: ContainersState::default(),
            search,
            load_task: None,
            cpu_task: None,
            poll_task: None,
            focus_handle: cx.focus_handle(),
            focused: None,
            context_target: None,
            needs_focus: false,
            loaded_once: false,
            language: Language::current(cx),
            drawer: None,
            drawer_open: None,
            engine_info: None,
        }
    }

    /// The connected engine, once a load has reached it: the toolbar's tag and
    /// the status bar's lead.
    pub fn engine_info(&self) -> Option<&EngineInfo> {
        self.engine_info.as_ref()
    }

    /// How many containers the engine has, once loaded.
    pub fn total(&self) -> Option<usize> {
        self.state.total()
    }

    /// Running and not-running counts, once loaded — the status bar's summary.
    pub fn run_counts(&self) -> Option<(usize, usize)> {
        self.state.total().map(|_| self.state.run_counts())
    }

    /// Loads the list the first time the page is shown, once.
    pub fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if !self.loaded_once {
            self.loaded_once = true;
            self.refresh(cx);
        }
    }

    /// Reloads the container list on the background executor. Keeps the current
    /// rows on screen while the load runs, then swaps them in and starts the CPU
    /// sweep. A failure becomes the error state.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state.begin_load();
        cx.notify();

        let engine = self.engine.clone();
        let want_info = self.engine_info.is_none();
        self.load_task = Some(cx.spawn(async move |this, cx| {
            let (result, info) = cx
                .background_executor()
                .spawn(async move { list_with_info(engine.as_ref(), want_info) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(rows) => {
                        this.state.set_rows(rows);
                        this.pick_first_if_none();
                        this.start_cpu_sweep(cx);
                    }
                    Err(error) => this.state.set_error(error.message()),
                }
                if info.is_some() {
                    this.engine_info = info;
                }
                cx.notify();
            });
        }));
    }

    /// Measures CPU and memory for each running container in turn, updating
    /// that single row as its reading arrives so the table fills in
    /// progressively rather than waiting on the slowest container.
    fn start_cpu_sweep(&mut self, cx: &mut Context<Self>) {
        let ids = self.state.running_ids();
        if ids.is_empty() {
            self.cpu_task = None;
            return;
        }

        let engine = self.engine.clone();
        self.cpu_task = Some(cx.spawn(async move |this, cx| {
            for id in ids {
                let engine = engine.clone();
                let fetch_id = id.clone();
                let usage = cx
                    .background_executor()
                    .spawn(async move { engine.usage(&fetch_id) })
                    .await
                    .unwrap_or_default();
                // Stop the sweep if the view is gone.
                if this
                    .update(cx, |this, cx| {
                        this.state.set_usage(&id, usage);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    /// Starts or stops the background auto-refresh loop. [`DockerView`] drives
    /// this so exactly the active, visible page polls. Idempotent: starting an
    /// already-running loop is a no-op, so it is safe to call on every page
    /// switch.
    ///
    /// [`DockerView`]: crate::views::DockerView
    pub fn set_polling(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if enabled {
            if self.poll_task.is_some() {
                return;
            }
            // Becoming the active page: pull keyboard focus to the list once so
            // arrow navigation works without a click first.
            self.needs_focus = true;
            self.start_poll_loop(cx);
            cx.notify();
        } else {
            self.poll_task = None;
        }
    }

    /// The auto-refresh loop: every [`POLL_INTERVAL`] it re-lists the containers on
    /// the background executor, merges the result incrementally (only changed rows
    /// re-render, and selection/scroll/expanded/search all survive), then sweeps
    /// live CPU for the running rows in the same task so sweeps never overlap. An
    /// unreachable engine degrades to the error state without spamming re-renders;
    /// the table returns on the next good tick. The whole cycle is sequential, so
    /// a slow engine simply slows the cadence rather than piling tasks up.
    fn start_poll_loop(&mut self, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        self.poll_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_INTERVAL).await;

                let want_info = this.read_with(cx, |this, _| this.engine_info.is_none());
                let Ok(want_info) = want_info else {
                    break; // the view is gone; stop the loop.
                };
                let list_engine = engine.clone();
                let (listed, info) = cx
                    .background_executor()
                    .spawn(async move { list_with_info(list_engine.as_ref(), want_info) })
                    .await;

                // Merge the fresh list (or record the error). The running ids come
                // back so the CPU sweep runs in this same task, never overlapping.
                let running = this.update(cx, |this, cx| {
                    if info.is_some() {
                        this.engine_info = info;
                        cx.notify();
                    }
                    match listed {
                        Ok(rows) => {
                            if this.state.merge_rows(rows) {
                                cx.notify();
                            }
                            Some(this.state.running_ids())
                        }
                        Err(error) => {
                            if this.state.set_poll_error(error.message()) {
                                cx.notify();
                            }
                            None
                        }
                    }
                });
                let running = match running {
                    Ok(running) => running,
                    Err(_) => break, // the view is gone; stop the loop.
                };

                if let Some(ids) = running {
                    for id in ids {
                        let usage_engine = engine.clone();
                        let fetch_id = id.clone();
                        let usage = cx
                            .background_executor()
                            .spawn(async move { usage_engine.usage(&fetch_id) })
                            .await
                            .unwrap_or_default();
                        if this
                            .update(cx, |this, cx| {
                                if this.state.set_usage(&id, usage) {
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
        }));
    }

    // ---- Keyboard navigation -------------------------------------------------

    /// Moves the keyboard highlight one row, in visible (grouped) order. An
    /// open drawer follows it, so arrowing down the list reads each row's logs.
    fn move_focus(&mut self, dir: FocusMove, window: &mut Window, cx: &mut Context<Self>) {
        let keys = self.state.visible_ids();
        self.focused = next_focus(&keys, self.focused.as_deref(), dir);
        if self.drawer_wanted(window)
            && let Some(id) = self.focused.clone()
        {
            self.pick(id, None, window, cx);
        }
        cx.notify();
    }

    fn on_move_up(&mut self, _: &DockerMoveUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_focus(FocusMove::Up, window, cx);
    }

    fn on_move_down(&mut self, _: &DockerMoveDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_focus(FocusMove::Down, window, cx);
    }

    /// Toggles the highlighted row's selection (space / x). A no-op when nothing
    /// is highlighted yet.
    fn on_toggle_select(&mut self, _: &DockerToggleSelect, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.focused.clone() {
            let selected = self.state.selection.is_selected(&id);
            self.state.selection.toggle(&id, !selected);
            cx.notify();
        }
    }

    fn on_refresh_action(&mut self, _: &DockerRefreshList, _: &mut Window, cx: &mut Context<Self>) {
        self.refresh(cx);
    }

    // ---- Right-click context menu --------------------------------------------

    fn on_context_start(&mut self, _: &DockerContextStart, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.context_target.clone() {
            self.run_lifecycle(id, Lifecycle::Start, cx);
        }
    }

    fn on_context_stop(&mut self, _: &DockerContextStop, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.context_target.clone() {
            self.run_lifecycle(id, Lifecycle::Stop, cx);
        }
    }

    fn on_context_restart(
        &mut self,
        _: &DockerContextRestart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.context_target.clone() {
            self.run_lifecycle(id, Lifecycle::Restart, cx);
        }
    }

    fn on_context_delete(
        &mut self,
        _: &DockerContextDelete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.context_target.clone()
            && let Some(row) = self.state.row(&id)
        {
            let name = row.name.clone();
            self.confirm_delete(id, name, window, cx);
        }
    }

    fn on_context_inspect(
        &mut self,
        _: &DockerContextInspect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.context_target.clone() {
            self.open_detail(DetailTab::Inspect, id, window, cx);
        }
    }

    fn on_context_logs(
        &mut self,
        _: &DockerContextLogs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.context_target.clone() {
            self.open_detail(DetailTab::Logs, id, window, cx);
        }
    }

    /// `enter` on the highlighted row: the keyboard equivalent of clicking it,
    /// which (re)opens the drawer on it. It only fires for the list itself — a
    /// focused search box propagates `enter` up to this context — and does
    /// nothing until a row is highlighted.
    fn on_open_detail(
        &mut self,
        _: &DockerOpenDetail,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A focused search box propagates `enter` up to this context; opening
        // the drawer on it would be a surprise, so hand the key back.
        if self
            .search
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx)
        {
            cx.propagate();
            return;
        }
        if let Some(id) = self.focused.clone() {
            self.pick(id, None, window, cx);
        }
    }

    // ---- The drawer ------------------------------------------------------------

    /// Picks a row: highlights it and shows it in the drawer, on `tab` if one is
    /// named (the context menu's Inspect / View Logs) or on whichever tab the
    /// drawer already has. Builds the drawer on first use.
    fn pick(
        &mut self,
        id: String,
        tab: Option<DetailTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focused = Some(id.clone());
        self.drawer_open = Some(true);
        self.point_drawer(id, tab, window, cx);
        cx.notify();
    }

    /// Points the drawer at `id`, building it the first time. No `notify`: the
    /// one caller that is not [`Self::pick`] is `render` itself, which draws
    /// the drawer in the same pass — and a notify from inside a render is the
    /// pattern the workspace rules forbid.
    fn point_drawer(
        &mut self,
        id: String,
        tab: Option<DetailTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = self.row_name(&id);
        match &self.drawer {
            Some(drawer) => drawer.update(cx, |view, cx| view.show(id, title, tab, window, cx)),
            None => {
                let engine = self.engine.clone();
                let request = DetailRequest::container(id, title, tab.unwrap_or(DetailTab::Logs));
                self.drawer = Some(cx.new(|cx| DetailView::new(engine, request, window, cx)));
            }
        }
    }

    /// Whether the drawer should be on screen, given something to show in it.
    fn drawer_wanted(&self, window: &Window) -> bool {
        self.drawer_open.unwrap_or(!is_stacked(window))
    }

    /// Highlights the first visible row when nothing is highlighted yet, or what
    /// was has been removed, so the drawer always has a container to describe.
    /// The drawer itself is pointed in `render`, which has the window this
    /// load's callback lacks.
    fn pick_first_if_none(&mut self) {
        if self
            .focused
            .as_deref()
            .is_none_or(|id| self.state.row(id).is_none())
        {
            self.focused = self.state.visible_ids().into_iter().next();
        }
    }

    fn open_detail(
        &mut self,
        tab: DetailTab,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick(id, Some(tab), window, cx);
    }

    /// The name of the row with this id, or the id itself if it has gone (a poll
    /// can remove a row between the right-click and the action).
    fn row_name(&self, id: &str) -> String {
        self.state
            .row(id)
            .map(|row| row.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    /// Runs a lifecycle call, then reloads so the table reflects the change.
    /// A failure surfaces as the inline action banner, keeping the rows.
    fn run_lifecycle(&mut self, id: String, action: Lifecycle, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        cx.spawn(async move |this, cx| {
            let call_engine = engine.clone();
            let call_id = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    match action {
                        Lifecycle::Start => call_engine.start(&call_id),
                        Lifecycle::Stop => call_engine.stop(&call_id),
                        Lifecycle::Restart => call_engine.restart(&call_id),
                        Lifecycle::Remove => call_engine.remove(&call_id),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => this.refresh(cx),
                Err(error) => {
                    this.state.set_action_error(error.message());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens the delete confirmation. Removal is destructive, so it never fires
    /// straight from the row button.
    fn confirm_delete(
        &mut self,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entity = cx.entity();
        window.open_alert_dialog(cx, move |alert, _window, cx| {
            let entity = entity.clone();
            let id = id.clone();
            alert
                .title(t(docker::Text::DeleteTitle, cx))
                .description(t(docker::Text::DeleteMessage(name.clone()), cx))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(t(shared::Text::Delete, cx))
                        .ok_variant(ButtonVariant::Danger)
                        .cancel_text(t(docker::Text::Cancel, cx))
                        .show_cancel(true),
                )
                .on_ok(move |_, _window, cx| {
                    entity.update(cx, |this, cx| {
                        this.run_lifecycle(id.clone(), Lifecycle::Remove, cx)
                    });
                    true
                })
        });
    }

    fn select_all(&mut self, checked: bool, cx: &mut Context<Self>) {
        if checked {
            self.state.selection.set_all(self.state.visible_ids());
        } else {
            self.state.selection.clear();
        }
        cx.notify();
    }

    /// Runs one lifecycle call across a set of containers on the background
    /// executor, then reloads. Each call is independent: one failure does not
    /// abort the rest, and the count that failed surfaces in the action banner
    /// after the refresh (which would otherwise clear it). `ids` is pre-filtered
    /// to those the action is valid for, so invalid rows are simply skipped.
    fn run_bulk(&mut self, ids: Vec<String>, action: Lifecycle, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let engine = self.engine.clone();
        cx.spawn(async move |this, cx| {
            let failures = cx
                .background_executor()
                .spawn(async move {
                    let mut failed = 0usize;
                    for id in ids {
                        let result = match action {
                            Lifecycle::Start => engine.start(&id),
                            Lifecycle::Stop => engine.stop(&id),
                            Lifecycle::Restart => engine.restart(&id),
                            Lifecycle::Remove => engine.remove(&id),
                        };
                        if result.is_err() {
                            failed += 1;
                        }
                    }
                    failed
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Refresh first (it clears any prior banner), then post the
                // partial-failure count so it survives the reload.
                this.refresh(cx);
                if failures > 0 {
                    this.state
                        .set_action_error(docker::Text::BulkFailures(failures).into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Confirms then bulk-deletes the whole selection. Destructive, so it always
    /// routes through the alert, mirroring the per-row Delete.
    fn confirm_bulk_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.state.selected_ids();
        if ids.is_empty() {
            return;
        }
        let count = ids.len();
        let entity = cx.entity();
        window.open_alert_dialog(cx, move |alert, _window, cx| {
            let entity = entity.clone();
            let ids = ids.clone();
            alert
                .title(t(docker::Text::BulkDeleteTitle, cx))
                .description(t(docker::Text::BulkDeleteMessage(count), cx))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(t(shared::Text::Delete, cx))
                        .ok_variant(ButtonVariant::Danger)
                        .cancel_text(t(docker::Text::Cancel, cx))
                        .show_cancel(true),
                )
                .on_ok(move |_, _window, cx| {
                    entity.update(cx, |this, cx| {
                        this.run_bulk(ids.clone(), Lifecycle::Remove, cx)
                    });
                    true
                })
        });
    }

    /// Re-pushes the search placeholder when the language changes, the same sweep
    /// the API Explorer does for its widget-held strings.
    fn sync_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        if language == self.language {
            return;
        }
        self.language = language;
        let placeholder = t(docker::Text::SearchPlaceholder, cx);
        self.search.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
    }

    // ---- Rendering -----------------------------------------------------------

    /// The All / Running / Stopped segment, drawn by `DockerView` at the left of
    /// the toolbar row beside the page switcher.
    pub fn toolbar_leading(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let current = self.state.filters().run();
        let selected = RunFilter::ALL
            .iter()
            .position(|run| *run == current)
            .unwrap_or(0);
        segmented(
            "docker-run-filter",
            RunFilter::ALL.map(|run| (t(run.label(), cx), None)),
            selected,
            {
                let view = cx.entity();
                move |ix, _, cx| {
                    view.update(cx, |this, cx| {
                        this.state.filters_mut().set_run(RunFilter::ALL[ix]);
                        cx.notify();
                    })
                }
            },
            cx,
        )
        .into_any_element()
    }

    /// Search, Refresh, the Filter popover and Create — this page's half of the
    /// toolbar row `DockerView` draws.
    pub fn toolbar_controls(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        h_flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(search_field(&self.search, cx).w(SEARCH_W))
            .child(
                Button::new("docker-refresh")
                    .small()
                    .ghost()
                    .icon(AppIcon::Refresh)
                    .text_color(dodo_ui::faint(cx))
                    .tooltip(t(docker::Text::Refresh, cx))
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .child(self.render_filter(cx))
            // Create is still a future placeholder — present, disabled and
            // tooltipped so it reads as a planned feature (see `lib.rs`).
            .child(coming_soon_button(
                "docker-create".into(),
                AppIcon::Plus,
                t(docker::Text::Create, cx),
                cx,
            ))
            .into_any_element()
    }

    /// The Filter button and its popover. The button reads "Filter" normally and
    /// "Filter (N)" in the primary tone when N filter types are active, so the
    /// toolbar shows at a glance that the list is narrowed.
    fn render_filter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.state.filters().active_count();
        let label = if active > 0 {
            t(docker::Text::FilterWithCount(active), cx)
        } else {
            t(docker::Text::Filter, cx)
        };
        let trigger = if active > 0 {
            dodo_ui::primary("docker-filter", label, false).h(px(28.))
        } else {
            ghost("docker-filter", label, false, cx)
        }
        .icon(AppIcon::Filter);

        Popover::new("docker-filter-popover")
            .anchor(Anchor::TopRight)
            .trigger(trigger)
            .child(self.render_filter_panel(cx))
    }

    /// The filter popover's body: a Status section, a Compose-project section and
    /// an Image section (each shown only when it has options), the Has-published-
    /// ports toggle, the Favorites placeholder, and Clear filters. Built eagerly
    /// with this view's `cx`, so each checkbox toggles the store directly.
    fn render_filter_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filters = self.state.filters();
        let projects = self.state.available_projects();
        let images = self.state.available_images();

        v_flex()
            .w(px(240.))
            .gap_3()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .child(t(docker::Text::FilterTitle, cx)),
                    )
                    .when(filters.is_active(), |row| {
                        row.child(
                            Button::new("docker-filter-clear")
                                .xsmall()
                                .ghost()
                                .label(t(docker::Text::FilterClear, cx))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.filters_mut().clear();
                                    cx.notify();
                                })),
                        )
                    }),
            )
            // Status — always present; the five filterable lifecycle states.
            .child(filter_section_title(t(docker::Text::ColumnStatus, cx), cx))
            .children(FILTERABLE_STATUSES.map(|status| {
                Checkbox::new(SharedString::from(format!("filter-status-{status:?}")))
                    .label(t(status.label(), cx))
                    .checked(filters.is_status_selected(status))
                    .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                        this.state.filters_mut().toggle_status(status, *checked);
                        cx.notify();
                    }))
            }))
            // Compose project — only when at least one project exists.
            .when(!projects.is_empty(), |panel| {
                panel
                    .child(filter_section_title(t(docker::Text::FilterProject, cx), cx))
                    .children(projects.into_iter().map(|project| {
                        let checked = filters.is_project_selected(&project);
                        Checkbox::new(SharedString::from(format!("filter-project-{project}")))
                            .label(SharedString::from(project.clone()))
                            .checked(checked)
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                this.state
                                    .filters_mut()
                                    .toggle_project(project.clone(), *checked);
                                cx.notify();
                            }))
                    }))
            })
            // Image — only when there is something to pick.
            .when(!images.is_empty(), |panel| {
                panel
                    .child(filter_section_title(t(docker::Text::ColumnImage, cx), cx))
                    .children(images.into_iter().map(|image| {
                        let checked = filters.is_image_selected(&image);
                        Checkbox::new(SharedString::from(format!("filter-image-{image}")))
                            .label(SharedString::from(image.clone()))
                            .checked(checked)
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                this.state
                                    .filters_mut()
                                    .toggle_image(image.clone(), *checked);
                                cx.notify();
                            }))
                    }))
            })
            // Has published ports (boolean) and the Favorites placeholder.
            .child(filter_section_title(t(docker::Text::ColumnPorts, cx), cx))
            .child(
                Checkbox::new("filter-published-ports")
                    .label(t(docker::Text::FilterPublishedPorts, cx))
                    .checked(filters.published_ports_only())
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.state.filters_mut().set_published_ports_only(*checked);
                        cx.notify();
                    })),
            )
            // Favorites is a future feature: a clearly-labelled, disabled stub.
            .child(
                Checkbox::new("filter-favorites")
                    .label(t(docker::Text::FilterFavorites, cx))
                    .checked(false)
                    .disabled(true),
            )
    }

    fn render_action_banner(&self, message: SharedString, cx: &App) -> impl IntoElement {
        div()
            .w_full()
            .flex_shrink_0()
            .mx_3()
            .my_2()
            .px_3()
            .py_2()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().danger)
            .bg(cx.theme().danger.opacity(0.1))
            .text_xs()
            .text_color(cx.theme().danger)
            .child(message)
    }

    /// The bulk-action bar, shown only while something is selected (the
    /// caller checks). Start and Stop enable only when the selection contains a
    /// container the action is valid for; Delete enables whenever anything is
    /// selected.
    fn render_bulk_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.state.selection.count();
        let startable = self.state.bulk_startable_ids();
        let stoppable = self.state.bulk_stoppable_ids();

        h_flex()
            .w_full()
            .flex_shrink_0()
            // Wrap the bulk buttons onto a second row at a narrow width rather
            // than clipping them, the same rule the toolbar follows.
            .flex_wrap()
            .items_center()
            .gap_2()
            .px(px(14.))
            .py(px(6.))
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().table_active)
            .text_size(scaled(12.))
            .font_medium()
            .child(t(docker::Text::BulkSelected(count), cx))
            .child(div().flex_1())
            .child(
                ghost_small(
                    "bulk-start",
                    t(docker::Text::BulkStart, cx),
                    startable.is_empty(),
                    cx,
                )
                .icon(AppIcon::Play)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let ids = this.state.bulk_startable_ids();
                    this.run_bulk(ids, Lifecycle::Start, cx);
                })),
            )
            .child(
                ghost_small(
                    "bulk-stop",
                    t(docker::Text::BulkStop, cx),
                    stoppable.is_empty(),
                    cx,
                )
                .icon(AppIcon::Stop)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let ids = this.state.bulk_stoppable_ids();
                    this.run_bulk(ids, Lifecycle::Stop, cx);
                })),
            )
            .child(
                ghost_small("bulk-delete", t(docker::Text::BulkDelete, cx), false, cx)
                    .text_color(cx.theme().danger)
                    .icon(AppIcon::Trash)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.confirm_bulk_delete(window, cx)),
                    ),
            )
            .child(
                ghost_small("bulk-clear", t(docker::Text::BulkClear, cx), false, cx).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.state.selection.clear();
                        cx.notify();
                    }),
                ),
            )
    }

    fn render_body(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        // Error wins over everything: the list could not be loaded.
        if let LoadStatus::Failed(message) = self.state.status() {
            return self.render_error(t(message.clone(), cx), cx);
        }
        // First load, nothing yet on screen: the non-blocking skeleton.
        if matches!(self.state.status(), LoadStatus::Loading) && !self.state.has_rows() {
            return loading_skeleton(6, cx).into_any_element();
        }
        // A completed load with no containers at all: the empty state.
        if self.state.is_empty() {
            return self.render_empty(cx);
        }
        self.render_table(cx)
    }

    fn render_error(&self, message: SharedString, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        error_state(t(docker::Text::UnreachableTitle, cx), message, cx)
            .child(
                ghost("docker-retry", t(docker::Text::Retry, cx), false, cx)
                    .icon(AppIcon::Refresh)
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .into_any_element()
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        empty_state(
            AppIcon::Inbox,
            t(docker::Text::NoContainers, cx),
            Some(t(docker::Text::NoContainersHint, cx)),
            cx,
        )
        .child(
            // The empty state's own Create button — a placeholder like the toolbar's.
            coming_soon_button(
                "docker-empty-create".into(),
                AppIcon::Plus,
                t(docker::Text::Create, cx),
                cx,
            ),
        )
        .into_any_element()
    }

    fn render_table(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let groups = self.state.visible_groups();

        // Rows exist but the search/filters hide them all: a centred empty note.
        if groups.is_empty() {
            return empty_state(AppIcon::Inbox, t(docker::Text::NoContainers, cx), None, cx)
                .into_any_element();
        }

        let all_selected = self
            .state
            .selection
            .all_selected(self.state.visible_ids().iter().map(String::as_str));
        let now = now_unix();

        // Materialise each group as its header row plus, when expanded, its
        // container rows. `render_*`'s return borrows `cx`, so this cannot be a
        // `map` closure.
        //
        // With no compose project anywhere there is nothing to group by, and a
        // lone "Ungrouped" header would only say so.
        let ungrouped = matches!(groups.as_slice(), [only] if only.key == GroupKey::Ungrouped);
        let mut blocks: Vec<gpui_kit::AnyElement> = Vec::new();
        for group in groups {
            let collapsed = !ungrouped && self.state.is_collapsed(&group.key);
            if !ungrouped {
                blocks.push(
                    self.render_group_header(&group, collapsed, cx)
                        .into_any_element(),
                );
            }
            if !collapsed {
                for row in &group.containers {
                    blocks.push(self.render_row(row.clone(), now, cx).into_any_element());
                }
            }
        }

        // One scroll container over both axes, with the header, the group headers
        // and the rows all sharing the minimum width — so a narrow window scrolls
        // the whole table sideways with the columns staying aligned.
        div()
            .id("docker-table-scroll")
            .size_full()
            .overflow_scroll()
            .child(
                // `w_full` + `min_w`: on a wide window the flex columns (Name,
                // Image, Ports) grow to fill the pane, so there is no dead space
                // on the right; below `TABLE_MIN_W` the min width wins and the
                // table scrolls horizontally instead of crushing those columns.
                v_flex()
                    .w_full()
                    .min_w(TABLE_MIN_W)
                    .child(self.render_header(all_selected, cx))
                    .children(blocks),
            )
            .into_any_element()
    }

    /// A compose-group header row: a chevron that toggles the group, the project
    /// name (or "Ungrouped"), the container count and a running summary coloured
    /// by the group's rolled-up status. Captions rather than tags, so a group is
    /// quieter than the containers in it. Clicking anywhere on it collapses or
    /// expands the group.
    fn render_group_header(
        &self,
        group: &ContainerGroup,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let key = group.key.clone();
        let title = match &group.key {
            GroupKey::Project(name) => SharedString::from(name.clone()),
            GroupKey::Ungrouped => t(docker::Text::Ungrouped, cx),
        };
        let chevron = if collapsed {
            AppIcon::ChevronRight
        } else {
            AppIcon::ChevronDown
        };
        let summary_color = group_status_color(group.status(), cx);

        h_flex()
            .id(SharedString::from(format!("group-{title}")))
            .w_full()
            .min_w(TABLE_MIN_W)
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .py(px(6.))
            .border_b_1()
            .border_color(cx.theme().border)
            .text_size(scaled(10.5))
            .text_color(faint(cx))
            .cursor_pointer()
            .hover(|this| this.bg(cx.theme().table_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.state.toggle_group(key.clone());
                cx.notify();
            }))
            .child(Icon::new(chevron).size(px(12.)))
            .child(div().font_semibold().child(title))
            .child(t(docker::Text::GroupContainers(group.total()), cx))
            .child(
                div()
                    .text_color(summary_color)
                    .child(t(docker::Text::GroupRunning(group.running_count()), cx)),
            )
    }

    fn render_header(&self, all_selected: bool, cx: &mut Context<Self>) -> impl IntoElement {
        table_header(cx)
            .min_w(TABLE_MIN_W)
            .child(
                div().w(SELECT_W).flex_shrink_0().child(
                    Checkbox::new("docker-select-all")
                        .checked(all_selected)
                        .tooltip(t(docker::Text::SelectAll, cx))
                        .on_click(
                            cx.listener(|this, checked: &bool, _, cx| {
                                this.select_all(*checked, cx)
                            }),
                        ),
                ),
            )
            .child(
                header_cell(t(docker::Text::ColumnContainer, cx))
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                header_cell(t(docker::Text::ColumnImage, cx))
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                header_cell(t(docker::Text::ColumnStatus, cx))
                    .w(STATUS_W)
                    .flex_shrink_0(),
            )
            .child(
                header_cell(t(docker::Text::ColumnPorts, cx))
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                header_cell(t(docker::Text::ColumnCpuMem, cx))
                    .w(USAGE_W)
                    .flex_shrink_0(),
            )
            .child(
                header_cell(t(docker::Text::ColumnLastStarted, cx))
                    .w(STARTED_W)
                    .flex_shrink_0(),
            )
            .child(
                header_cell(t(docker::Text::ColumnActions, cx))
                    .w(ACTIONS_W)
                    .flex_shrink_0(),
            )
    }

    fn render_row(&self, row: Container, now: i64, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.state.selection.is_selected(&row.id);
        let focused = self.focused.as_deref() == Some(row.id.as_str());
        let status = row.status;
        let ports = format_ports(&row.ports);
        let started = RelativeTime::since(row.started_at, now);
        let focus_handle = self.focus_handle.clone();

        // Tinted when it is the picked row — the one the drawer shows, and the
        // keyboard's highlight.
        table_row(SharedString::from(format!("crow-{}", row.id)), focused, cx)
            .min_w(TABLE_MIN_W)
            .cursor_pointer()
            // A click anywhere on the row picks it. The row's own buttons and
            // checkbox do not stop the click, so pressing Stop also picks the
            // row it stopped — the drawer then shows what was acted on.
            .on_click(cx.listener({
                let id = row.id.clone();
                move |this, _, window, cx| this.pick(id.clone(), None, window, cx)
            }))
            // Record which row a right-click targets, before the menu builds, so
            // the context actions know which container to act on.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener({
                    let id = row.id.clone();
                    move |this, _, _, _| this.context_target = Some(id.clone())
                }),
            )
            .child(
                div().w(SELECT_W).flex_shrink_0().child(
                    Checkbox::new(SharedString::from(format!("sel-{}", row.id)))
                        .checked(selected)
                        .tooltip(t(docker::Text::SelectRow, cx))
                        .on_click(cx.listener({
                            let id = row.id.clone();
                            move |this, checked: &bool, _, cx| {
                                this.state.selection.toggle(&id, *checked);
                                cx.notify();
                            }
                        })),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_semibold()
                    .child(SharedString::from(row.name.clone())),
            )
            .child(
                data_cell(SharedString::from(row.image.clone()), cx)
                    .flex_1()
                    .min_w_0(),
            )
            .child(h_flex().w(STATUS_W).flex_shrink_0().child(dot_tag(
                t(status.label(), cx),
                status.color(cx),
                cx,
            )))
            .child(
                data_cell(
                    if ports.is_empty() {
                        SharedString::from("—")
                    } else {
                        SharedString::from(ports)
                    },
                    cx,
                )
                .flex_1()
                .min_w_0(),
            )
            .child(div().w(USAGE_W).flex_shrink_0().child(usage_cell(&row, cx)))
            .child(
                div()
                    .w(STARTED_W)
                    .flex_shrink_0()
                    .truncate()
                    .text_size(scaled(11.))
                    .text_color(cx.theme().muted_foreground)
                    .child(t(started.label(), cx)),
            )
            .child(
                div()
                    .w(ACTIONS_W)
                    .flex_shrink_0()
                    .child(self.render_actions(&row, cx)),
            )
            // Right-click menu: the lifecycle four mirror the row buttons and are
            // state-aware; Inspect / View Logs / Open Terminal are disabled
            // "coming soon" placeholders a later round fills in. Actions dispatch
            // to this view's focus handle and route through the same service layer
            // off the UI thread.
            .context_menu(move |menu, _window, cx| {
                container_context_menu(menu, status, focus_handle.clone(), cx)
            })
    }

    /// The drawer: a header naming the picked container with its status tag,
    /// Refresh and Close, over the [`DetailView`]. `None` when it is not wanted
    /// or there is no container to describe; see the module doc. `stacked` lays
    /// it under the table instead of beside it.
    fn render_drawer(
        &self,
        stacked: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        if !self.drawer_wanted(window) || matches!(self.state.status(), LoadStatus::Failed(_)) {
            return None;
        }
        let drawer = self.drawer.clone()?;
        let row = self.state.row(drawer.read(cx).target())?;
        let reload = drawer.clone();

        let header = pane_header(cx)
            .child(
                pane_title(row.name.clone())
                    .flex_1()
                    .font_family(cx.theme().mono_font_family.clone()),
            )
            .child(tag(t(row.status.label(), cx), row.status.color(cx), cx))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .child(
                        Button::new("docker-drawer-refresh")
                            .small()
                            .ghost()
                            .icon(AppIcon::Refresh)
                            .text_color(faint(cx))
                            .tooltip(t(docker::Text::Refresh, cx))
                            .on_click(move |_, window, cx| {
                                reload.update(cx, |view, cx| view.reload(window, cx));
                            }),
                    )
                    .child(
                        Button::new("docker-drawer-close")
                            .small()
                            .ghost()
                            .icon(AppIcon::Close)
                            .text_color(faint(cx))
                            .tooltip(t(docker::Text::ClosePanel, cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.drawer_open = Some(false);
                                cx.notify();
                            })),
                    ),
            );

        Some(
            v_flex()
                .flex_shrink_0()
                .min_h_0()
                .bg(dodo_ui::surface(cx))
                .border_color(cx.theme().border)
                .when(stacked, |this| {
                    this.w_full()
                        .h(relative(0.5))
                        .max_h(DRAWER_STACKED_H)
                        .border_t_1()
                })
                .when(!stacked, |this| this.w(DRAWER_W).h_full().border_l_1())
                .child(header)
                .child(div().flex_1().min_h_0().child(drawer))
                .into_any_element(),
        )
    }

    fn render_actions(&self, row: &Container, cx: &mut Context<Self>) -> impl IntoElement {
        let status = row.status;
        // Lifecycle only: the drawer's tabs are Inspect and Logs now. Start and
        // Stop are one labelled toggle — the template's single row action — that
        // offers Stop for anything stoppable and otherwise Start, disabled for a
        // state that allows neither (restarting, removing).
        let (toggle, label) = if status.can_stop() {
            (Lifecycle::Stop, docker::Text::Stop)
        } else {
            (Lifecycle::Start, docker::Text::Start)
        };
        h_flex()
            // The buttons are taller than the row's text; they give the height
            // back so the row keeps the design's rhythm.
            .my(px(-3.))
            .child(
                ghost_small(
                    SharedString::from(format!("toggle-{}", row.id)),
                    t(label, cx),
                    !(status.can_stop() || status.can_start()),
                    cx,
                )
                .mr_1()
                .on_click(cx.listener({
                    let id = row.id.clone();
                    move |this, _, _, cx| this.run_lifecycle(id.clone(), toggle, cx)
                })),
            )
            .child(action_button(
                SharedString::from(format!("restart-{}", row.id)),
                AppIcon::Restart,
                t(docker::Text::Restart, cx),
                status.can_restart(),
                cx.listener({
                    let id = row.id.clone();
                    move |this, _, _, cx| this.run_lifecycle(id.clone(), Lifecycle::Restart, cx)
                }),
                cx,
            ))
            .child(action_button(
                SharedString::from(format!("delete-{}", row.id)),
                AppIcon::Trash,
                t(shared::Text::Delete, cx),
                true,
                cx.listener({
                    let id = row.id.clone();
                    let name = row.name.clone();
                    move |this, _, window, cx| {
                        this.confirm_delete(id.clone(), name.clone(), window, cx)
                    }
                }),
                cx,
            ))
    }
}

impl Focusable for ContainersView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ContainersView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_language(window, cx);

        // On becoming the active page, pull focus to the list once so arrow-key
        // navigation works before the user clicks anything.
        if self.needs_focus {
            self.needs_focus = false;
            self.focus_handle.focus(window, cx);
        }

        // A load can highlight a row before any window is to hand; point the
        // drawer at it here, once, so the page opens already describing it.
        if self.drawer_wanted(window)
            && let Some(id) = self.focused.clone()
            && self
                .drawer
                .as_ref()
                .is_none_or(|drawer| drawer.read(cx).target() != id)
        {
            self.point_drawer(id, None, window, cx);
        }

        let action_error = self
            .state
            .action_error()
            .map(|message| t(message.clone(), cx));
        let stacked = is_stacked(window);
        let drawer = self.render_drawer(stacked, window, cx);
        let has_selection = !self.state.selection.is_empty();

        v_flex()
            .size_full()
            // The Docker list's key-binding scope: arrow/space/x/refresh actions
            // fire only while this page holds focus, and a focused search box
            // (a deeper context) still takes the arrows for text editing.
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_move_up))
            .on_action(cx.listener(Self::on_move_down))
            .on_action(cx.listener(Self::on_toggle_select))
            .on_action(cx.listener(Self::on_open_detail))
            .on_action(cx.listener(Self::on_refresh_action))
            .on_action(cx.listener(Self::on_context_start))
            .on_action(cx.listener(Self::on_context_stop))
            .on_action(cx.listener(Self::on_context_restart))
            .on_action(cx.listener(Self::on_context_delete))
            .on_action(cx.listener(Self::on_context_inspect))
            .on_action(cx.listener(Self::on_context_logs))
            .overflow_hidden()
            .when(has_selection, |this| this.child(self.render_bulk_bar(cx)))
            .when_some(action_error, |this, message| {
                this.child(self.render_action_banner(message, cx))
            })
            .child(
                div()
                    .flex()
                    .when(stacked, |this| this.flex_col())
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(self.render_body(cx)),
                    )
                    .children(drawer),
            )
    }
}

/// Whether the window is too narrow for the drawer beside the table.
fn is_stacked(window: &Window) -> bool {
    window.viewport_size().width < STACK_BELOW
}

/// A small section heading inside the filter popover.
fn filter_section_title(label: SharedString, cx: &App) -> impl IntoElement {
    div()
        .text_xs()
        .font_medium()
        .text_color(cx.theme().muted_foreground)
        .child(label)
}

/// The colour of a group's running summary: success when all up, muted when all
/// stopped, warning for a partial mix — the same semantic tones the per-row
/// status badge uses.
fn group_status_color(status: GroupStatus, cx: &App) -> gpui_kit::Hsla {
    match status {
        GroupStatus::AllRunning => cx.theme().success,
        GroupStatus::PartiallyRunning => cx.theme().warning,
        GroupStatus::NoneRunning => faint(cx),
    }
}

/// Builds the per-row right-click menu. Inspect and View Logs open the
/// read-only detail panel and are always available; the lifecycle three are
/// enabled by the same status predicates as the row buttons; a separator sets
/// off Delete; and a "Coming soon" label heads what the module still stubs
/// (Open Terminal, Stats), disabled so they read as future features rather than
/// broken controls. `action_context` points the actions at the view's focus
/// handle so its `on_action` handlers catch them.
fn container_context_menu(
    menu: PopupMenu,
    status: ContainerStatus,
    focus: FocusHandle,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    menu.action_context(focus)
        .menu_with_icon(
            t(docker::Text::Inspect, cx),
            AppIcon::Eye,
            Box::new(DockerContextInspect),
        )
        .menu_with_icon(
            t(docker::Text::ViewLogs, cx),
            AppIcon::File,
            Box::new(DockerContextLogs),
        )
        .separator()
        .menu_with_icon_and_disabled(
            t(docker::Text::Start, cx),
            AppIcon::Play,
            Box::new(DockerContextStart),
            !status.can_start(),
        )
        .menu_with_icon_and_disabled(
            t(docker::Text::Stop, cx),
            AppIcon::Stop,
            Box::new(DockerContextStop),
            !status.can_stop(),
        )
        .menu_with_icon_and_disabled(
            t(docker::Text::Restart, cx),
            AppIcon::Restart,
            Box::new(DockerContextRestart),
            !status.can_restart(),
        )
        .separator()
        .menu_with_icon(
            t(shared::Text::Delete, cx),
            AppIcon::Trash,
            Box::new(DockerContextDelete),
        )
        .separator()
        .label(t(docker::Text::ComingSoonLabel, cx))
        .menu_with_icon_and_disabled(
            t(docker::Text::OpenTerminal, cx),
            AppIcon::SquareCode,
            Box::new(DockerContextTerminal),
            true,
        )
        .menu_with_icon_and_disabled(
            t(docker::Text::Stats, cx),
            AppIcon::Sliders,
            Box::new(DockerContextStats),
            true,
        )
}

/// The CPU / Mem cell's text: "12% · 184 MB" once measured, an ellipsis while a
/// running container's reading is in flight, zeroes for a container with no
/// process to measure, and a dash for the states in between. Numbers, units and
/// symbols are not language, so they are not translated. A reading with only
/// one half shows that half.
fn usage_label(row: &Container) -> String {
    let cpu = row
        .cpu_percent
        .map(|percent| format!("{}%", glance(percent)));
    let memory = row.memory_bytes.map(|bytes| {
        let size = format_size(i64::try_from(bytes).unwrap_or(i64::MAX));
        let unit = size.find(char::is_alphabetic).unwrap_or(size.len());
        let (value, unit) = size.split_at(unit);
        format!("{} {unit}", glance(value.parse().unwrap_or_default()))
    });
    match (cpu, memory) {
        (Some(cpu), Some(memory)) => format!("{cpu} · {memory}"),
        (Some(only), None) | (None, Some(only)) => only,
        (None, None) => match row.status {
            ContainerStatus::Running => "…",
            ContainerStatus::Exited | ContainerStatus::Created | ContainerStatus::Dead => {
                "0% · 0 MB"
            }
            _ => "—",
        }
        .to_string(),
    }
}

/// A figure to be glanced at down a column: whole from ten up, one decimal
/// below, and never a trailing ".0".
fn glance(value: f64) -> String {
    let decimals = usize::from(value < 9.95 && (value - value.round()).abs() >= 0.05);
    format!("{value:.decimals$}")
}

/// How full the CPU spark bar is: the percent of one core, capped at a full
/// bar. A multi-core container past 100% reads as full rather than overflowing;
/// the exact figure is beside the bar.
fn spark_fraction(cpu_percent: Option<f64>) -> f32 {
    (cpu_percent.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32
}

/// The CPU / Mem cell: a thin spark bar for the CPU share, then the figures.
fn usage_cell(row: &Container, cx: &App) -> impl IntoElement {
    let fraction = spark_fraction(row.cpu_percent);
    h_flex()
        .items_center()
        .gap_1p5()
        .min_w_0()
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(scaled(11.))
        .child(
            div()
                .w(SPARK_W)
                .h(SPARK_H)
                .flex_shrink_0()
                .rounded_full()
                .overflow_hidden()
                // The track colour on the canvas; in a light theme those two are
                // one white, so there the bar is drawn in the rule's grey.
                .bg(if cx.theme().is_dark() {
                    dodo_ui::track(cx)
                } else {
                    cx.theme().border
                })
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded_full()
                        .bg(cx.theme().primary),
                ),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(SharedString::from(usage_label(row))),
        )
}

/// One list call, and — while the engine is still unidentified and the list
/// came back — one `/version` call after it on the same background thread, so
/// the toolbar's tag costs no task of its own. A failed version call is simply
/// no tag; the list is what the page needs.
fn list_with_info(
    engine: &dyn DockerEngine,
    want_info: bool,
) -> (Result<Vec<Container>, DockerError>, Option<EngineInfo>) {
    let rows = engine.list_containers();
    let info = if want_info && rows.is_ok() {
        engine.engine_info().ok()
    } else {
        None
    };
    (rows, info)
}

#[cfg(test)]
mod tests {
    use super::{spark_fraction, usage_label};
    use crate::models::container::Container;
    use crate::models::status::ContainerStatus;

    fn row(status: ContainerStatus, cpu: Option<f64>, memory: Option<u64>) -> Container {
        Container {
            id: "id".into(),
            name: "name".into(),
            image: "img".into(),
            status,
            ports: Vec::new(),
            compose_project: None,
            started_at: None,
            cpu_percent: cpu,
            memory_bytes: memory,
        }
    }

    #[test]
    fn the_usage_cell_reads_both_halves_or_says_why_not() {
        let running = ContainerStatus::Running;
        assert_eq!(
            usage_label(&row(running, Some(12.0), Some(184_000_000))),
            "12% · 184 MB"
        );
        assert_eq!(usage_label(&row(running, Some(3.5), None)), "3.5%");
        assert_eq!(usage_label(&row(running, None, None)), "…");
        assert_eq!(
            usage_label(&row(running, Some(0.42), Some(1_500_000_000))),
            "0.4% · 1.5 GB"
        );
        assert_eq!(usage_label(&row(running, Some(9.97), Some(0))), "10% · 0 B");
        assert_eq!(
            usage_label(&row(ContainerStatus::Exited, None, None)),
            "0% · 0 MB"
        );
        // A paused container still holds its memory; nothing here read it.
        assert_eq!(usage_label(&row(ContainerStatus::Paused, None, None)), "—");
    }

    #[test]
    fn the_spark_bar_is_one_core_wide_and_never_overflows() {
        assert_eq!(spark_fraction(None), 0.0);
        assert_eq!(spark_fraction(Some(25.0)), 0.25);
        assert_eq!(spark_fraction(Some(250.0)), 1.0);
        assert_eq!(spark_fraction(Some(-1.0)), 0.0);
    }
}
