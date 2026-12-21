//! dodo's JSON formatter tool: a workspace of JSON tabs.
//!
//! The binary consumes [`JsonFormatter`] and aliases this crate back to
//! `crate::json_formatter`, so its tool-table call site is unchanged.
//!
//! Tabs, their order, dragging them between groups, splitting and closing are
//! all gpui-component's `DockArea`; this crate only supplies the panel
//! ([`tab`]) and decides **where a pasted document lands**:
//!
//! - In an editor that has text, `Cmd+V` / `Ctrl+V` is the editor's own paste.
//! - In an empty tab's editor, a JSON document fills that tab, formatted.
//! - Outside any text input, a JSON document fills the focused tab if it is
//!   empty and otherwise opens a new tab beside it.
//! - Clipboard text that is not a JSON object or array is never claimed here.
//!   It goes wherever it went before: the editor, quick navigation, or nowhere.
//!
//! Tabs, their text and indent, and the splits survive a restart; [`persist`]
//! owns the file. Changes are saved after [`SAVE_DELAY`] of quiet, at quit, and
//! when the workspace is dropped.
//!
//! Closing is the one thing taken back from the dock: its close has no hook to
//! ask first from, and its "Close" label is compiled in without Vietnamese. So
//! every tab answers `closable() == false`, which withdraws all of the dock's
//! own close paths, and draws its own X and menu entry ([`tab`]), both ending
//! in [`JsonFormatter::request_close`].
//!
//! Each tab's toolbar, live validity badge and Split Tree are [`tab`]'s; the
//! shell's status bar reads the badge through [`JsonFormatter::status_detail`].

use std::time::Duration;

use dodo_i18n as i18n;

mod outline;
mod persist;
mod tab;

pub use persist::load;

#[cfg(test)]
mod tests;

use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::dialog::DialogButtonProps;
use gpui_kit::component::dock::{
    DockArea, DockEvent, DockLayout, DockPlacement, DockSkin, InsertTarget, PaneRef, PanelId,
    PanelStyle, panel_handle, register_panel,
};
use gpui_kit::component::{ActiveTheme, WindowExt as _};
use gpui_kit::*;

use crate::i18n::{json_formatter, t};
use crate::persist::TabData;
use crate::tab::JsonTab;

/// How long the workspace must be quiet before a change is written.
const SAVE_DELAY: Duration = Duration::from_millis(600);

actions!(
    json_formatter,
    [
        /// Open the clipboard's JSON document in a tab. Propagates when the
        /// clipboard holds anything else.
        PasteJson
    ]
);

const KEY_CONTEXT: &str = "JsonFormatter";

/// Focus is inside this tool and in no text input. See `quick_nav`'s module
/// doc in the binary for why `!Input` is the way to say the second half.
const PASTE_CONTEXT: &str = "JsonFormatter && !Input";

/// Registers the tool's paste bindings and the builder that restores its tabs.
/// Call after `gpui_kit::component::init`.
pub fn init(cx: &mut App) {
    register_panel(cx, persist::TAB_PANEL, |context, window, cx| {
        let data = tab::data_from(context.info());
        panel_handle(cx.new(|cx| JsonTab::restore(data, window, cx)))
    });
    cx.bind_keys([
        KeyBinding::new("cmd-v", PasteJson, Some(PASTE_CONTEXT)),
        KeyBinding::new("ctrl-v", PasteJson, Some(PASTE_CONTEXT)),
    ]);
}

/// Whether `text` is a JSON object or array. A bare `42` or `"word"` parses as
/// JSON too, and is not something anybody means to open a tab for.
fn is_json_document(text: &str) -> bool {
    matches!(text.trim_start().as_bytes().first(), Some(b'{' | b'['))
        && serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
}

/// The JSON formatter tool: a dock of independent [`JsonTab`]s.
pub struct JsonFormatter {
    dock: Entity<DockArea>,
    /// Every open tab. The dock owns their arrangement; this is only for
    /// finding the one a paste is aimed at. Never empty: the dock refuses to
    /// close its last panel.
    tabs: Vec<Entity<JsonTab>>,
    /// The tab last displayed or clicked, for a paste arriving while focus is
    /// outside every tab.
    last: Option<WeakEntity<JsonTab>>,
    next_number: usize,
    focus: FocusHandle,
    /// The pending debounced save. Dropping it cancels it.
    save: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl JsonFormatter {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (dock, skin) = DockSkin::dock_area("json-formatter", None, window, cx);
        skin.set_panel_style(PanelStyle::TabBar, cx);
        skin.set_close_button_visible(true, cx);
        skin.set_toggle_button_visible(false, cx);

        let mut this = Self {
            dock,
            tabs: Vec::new(),
            last: None,
            next_number: 1,
            focus: cx.focus_handle(),
            save: None,
            _subscriptions: Vec::new(),
        };
        if !this.restore(window, cx) {
            let first = this.build_tab(window, cx);
            this.dock.update(cx, |dock, cx| {
                let layout = DockLayout::tabs().panel_view(panel_handle(first), cx);
                dock.set_center(layout, window, cx);
            });
        }

        this._subscriptions = vec![
            cx.subscribe(&this.dock, |this, _, event: &DockEvent, cx| {
                if matches!(event, DockEvent::LayoutChanged) {
                    this.schedule_save(cx);
                }
            }),
            cx.on_app_quit(|this, cx| {
                let write = this.save_now(cx);
                async move {
                    if let Some(write) = write {
                        write.await;
                    }
                }
            }),
            cx.on_release(|this, cx| {
                if let Some(write) = this.save_now(cx) {
                    write.detach();
                }
            }),
        ];
        this
    }

    /// Opens the saved tabs and splits. `false` if there are none.
    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(state) = persist::saved(cx) else {
            return false;
        };
        let workspace = cx.weak_entity();
        self.tabs = self.dock.update(cx, |dock, cx| {
            if dock.load(state, window, cx).is_err() {
                return Vec::new();
            }
            let mut ids = Vec::new();
            if let Some(tree) = dock.layout(DockPlacement::Center) {
                tree.root().walk(&mut |node| {
                    if let PaneRef::Tabs { panels, .. } = node.kind() {
                        ids.extend_from_slice(panels);
                    }
                });
            }
            ids.into_iter()
                .filter_map(|id| dock.panel(id)?.view().downcast::<JsonTab>().ok())
                .collect()
        });
        for tab in &self.tabs {
            let number = tab.update(cx, |tab, _| {
                tab.workspace = workspace.clone();
                tab.number
            });
            self.next_number = self.next_number.max(number.saturating_add(1));
        }
        !self.tabs.is_empty()
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let write = this.update(cx, |this, cx| this.save_now(cx));
            if let Ok(Some(write)) = write {
                // Detached: a later edit replaces this task, and must not
                // cancel a write that has already been recorded as current.
                write.detach();
            }
        }));
    }

    fn save_now(&self, cx: &mut App) -> Option<Task<()>> {
        let state = self.dock.read(cx).dump(cx);
        persist::save(state, cx)
    }

    /// The dock will not close its last panel, and neither does this.
    fn can_close(&self, tab: &Entity<JsonTab>) -> bool {
        self.tabs.len() > 1 && self.tabs.contains(tab)
    }

    /// Every way of closing a tab comes through here. A tab with text asks
    /// first; an empty one just goes.
    fn request_close(
        &mut self,
        tab: &Entity<JsonTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_close(tab) {
            return;
        }
        if tab.read(cx).is_empty(cx) {
            self.close_tab(tab, window, cx);
            return;
        }

        let number = tab.read(cx).number;
        let workspace = cx.weak_entity();
        let tab = tab.downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let workspace = workspace.clone();
            let tab = tab.clone();
            alert
                .title(t(json_formatter::Text::CloseTabTitle(number), cx))
                .description(t(json_formatter::Text::CloseTabMessage, cx))
                .button_props(
                    DialogButtonProps::default()
                        .ok_text(t(json_formatter::Text::CloseTab, cx))
                        .ok_variant(ButtonVariant::Danger)
                        .cancel_text(t(json_formatter::Text::Cancel, cx))
                        .show_cancel(true),
                )
                .on_ok(move |_, window, cx| {
                    if let Some(tab) = tab.upgrade() {
                        _ = workspace.update(cx, |workspace, cx| {
                            workspace.close_tab(&tab, window, cx);
                        });
                    }
                    true
                })
        });
    }

    fn close_tab(&mut self, tab: &Entity<JsonTab>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_close(tab) {
            return;
        }
        self.tabs.retain(|open| open != tab);
        self.dock
            .update(cx, |dock, cx| dock.remove_panel(tab.clone(), window, cx));
    }

    fn build_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<JsonTab> {
        let number = self.next_number;
        self.next_number += 1;
        let workspace = cx.weak_entity();
        let tab = cx.new(|cx| JsonTab::new(number, workspace, window, cx));
        self.tabs.push(tab.clone());
        tab
    }

    /// Adds an empty tab to the tab group that holds `beside`, displayed.
    fn new_tab(
        &mut self,
        beside: &Entity<JsonTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<JsonTab> {
        let tab = self.build_tab(window, cx);
        let id = PanelId::from(tab.entity_id());
        let beside = PanelId::from(beside.entity_id());
        self.dock.update(cx, |dock, cx| {
            let tree = dock.layout(DockPlacement::Center);
            let group = tree.and_then(|tree| tree.find_panel_node(beside));
            // `add_panel_view` can only add to the first group, so what that
            // group displays is put back after the tab moves on to its own.
            let mut first = None;
            if let Some(tree) = tree {
                tree.root().walk(&mut |node| {
                    if let PaneRef::Tabs { panels, active_ix } = node.kind()
                        && first.is_none()
                    {
                        first = Some((node.id(), panels.get(active_ix).copied()));
                    }
                });
            }

            dock.add_panel_view(
                panel_handle(tab.clone()),
                DockPlacement::Center,
                None,
                window,
                cx,
            );
            if let (Some(node), Some((first, displayed))) = (group, first)
                && node != first
            {
                let target = InsertTarget::Tabs {
                    node,
                    ix: None,
                    activate: true,
                };
                dock.move_panel(id, target, window, cx);
                if let Some(displayed) = displayed {
                    dock.select_panel(displayed, window, cx);
                }
            }
        });
        self.last = Some(tab.downgrade());
        tab
    }

    /// The tab bar's `+`. The new editor takes focus, ready to type or paste.
    fn open_empty_tab(
        &mut self,
        beside: &Entity<JsonTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = self.new_tab(beside, window, cx);
        let editor = tab.read(cx).input.focus_handle(cx);
        window.focus(&editor, cx);
    }

    /// The focused tab, or the last one used when focus is elsewhere.
    fn target(&self, window: &Window, cx: &App) -> Option<Entity<JsonTab>> {
        let last = self.last.as_ref().and_then(WeakEntity::upgrade);
        self.tabs
            .iter()
            .find(|tab| tab.read(cx).focus.contains_focused(window, cx))
            .or_else(|| self.tabs.iter().find(|tab| Some(*tab) == last.as_ref()))
            .or(self.tabs.first())
            .cloned()
    }

    /// Loads `text` into the target tab if that is empty, else into a new tab
    /// beside it, and formats it. Returns the tab that took it.
    fn open_text(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<JsonTab>> {
        let target = self.target(window, cx)?;
        let tab = if target.read(cx).is_empty(cx) {
            let id = PanelId::from(target.entity_id());
            self.dock
                .update(cx, |dock, cx| dock.select_panel(id, window, cx));
            target
        } else {
            self.new_tab(&target, window, cx)
        };
        tab.update(cx, |tab, cx| tab.load(text, window, cx));
        Some(tab)
    }

    /// Quick navigation's entry point. Text routed here that does not parse
    /// still opens, with the same banner and diagnostic Format would show.
    pub fn accept_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_text(text, window, cx);
    }

    /// The status bar's figures: the tab last used and what its badge says.
    pub fn status_detail(&self, cx: &App) -> Option<SharedString> {
        let tab = self
            .last
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .or_else(|| self.tabs.first().cloned())?;
        let tab = tab.read(cx);
        let title = t(json_formatter::Text::TabTitle(tab.number), cx);
        Some(match tab.badge_text(cx) {
            Some(badge) => format!("{title} · {badge}").into(),
            None => title,
        })
    }

    /// Takes the clipboard if it holds a JSON document. `false` leaves the
    /// keystroke to whoever is next, so the caller should propagate it.
    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(text) = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| is_json_document(text))
        else {
            return false;
        };
        let Some(tab) = self.open_text(text, window, cx) else {
            return false;
        };
        // The tab, not its editor: the next paste should open another tab.
        let focus = tab.read(cx).focus.clone();
        window.focus(&focus, cx);
        true
    }
}

impl Render for JsonFormatter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .overflow_hidden()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PasteJson, window, cx| {
                if !this.paste(window, cx) {
                    cx.propagate();
                }
            }))
            .child(self.dock.clone())
    }
}
