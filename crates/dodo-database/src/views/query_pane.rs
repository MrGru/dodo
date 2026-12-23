//! The right-hand side: the tab strip and query editor above, the result below.
//!
//! The two are a `v_resizable` pair with the editor sized and the result taking
//! the rest, because the result is what grows.
//!
//! # The tab strip
//!
//! One row per open query, drawn from
//! [`QueryTabs`](crate::state::tabs::QueryTabs). A tab's label is
//! short, fixed-length text, so it is `flex_shrink_0().whitespace_nowrap()`: a
//! `flex_1().min_w_0()` label wraps the moment anything competes for width, and
//! a strip of tabs is exactly that.
//!
//! # The footer is the point of this file
//!
//! It states the row count, the elapsed time, the statement that produced them,
//! and — when the page budget stopped the read — says so in as many words. The
//! text comes from
//! [`Outcome::footer`](crate::state::query::Outcome::footer), which is
//! pure and tested, so what the footer claims is checked without a database.

use dodo_ui::{
    Tab, code_editor, faint, ghost, ghost_small, pane_header, primary, scaled, shortcut_chip,
    surface, tag, underline_tabs,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::resizable::{resizable_panel, v_resizable};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, IntoElement, Keystroke, ParentElement as _, Pixels, SharedString,
    Styled as _, Window, div, px,
};

use crate::EXECUTE_SHORTCUT;
use crate::app_icon::AppIcon;
use crate::components::notice::{Tone, notice};
use crate::components::states::{empty_state, error_state};
use crate::i18n::{Str, db_catalog, db_query, t};
use crate::models::engine::Address;
use crate::services::export::ExportFormat;
use crate::state::query::{QueryState, format_elapsed};
use crate::views::database::{DatabaseView, EDITOR_HEIGHT, EDITOR_MIN};
use crate::views::result_grid;

impl DatabaseView {
    pub(super) fn render_workspace(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let wide = window.viewport_size().width >= WIDE_VIEWPORT;
        if self.detail.is_some() {
            return self.render_object_detail(wide, cx);
        }

        // Nothing is selected but connections exist: the editor would have
        // nowhere to send a statement, so the pane says which choice is
        // missing rather than showing a dead Execute button.
        if self.connections.selected().is_none() && !self.connections.is_empty() {
            return empty_state(
                AppIcon::Database,
                t(db_query::Text::SelectConnection, cx),
                Some(t(db_query::Text::SelectConnectionHint, cx)),
                cx,
            )
            .into_any_element();
        }

        let editor = self.render_editor(wide, cx);
        let result = self.render_result(wide, cx);

        v_flex()
            .size_full()
            // `min_w_0` is load-bearing on a flex item beside a resizable
            // panel: without it the widest child — a wide result row — sets
            // this column's width and pushes the divider off the window.
            .min_w_0()
            .child(
                v_resizable("db-rows")
                    .with_state(&self.inner_split)
                    .child(
                        resizable_panel()
                            .size(EDITOR_HEIGHT)
                            .size_range(EDITOR_MIN..px(1200.))
                            .child(editor),
                    )
                    .child(resizable_panel().child(result)),
            )
            .into_any_element()
    }

    /// The pane header: the open queries as underline tabs, and the editor's
    /// actions at the right end of the same bar — the redesign's one header
    /// row with `Run ⌘↵` as its primary action.
    ///
    /// The tab strip is what gives way on a narrow window: it scrolls, and every
    /// action stays reachable. In a wide one the database the statement will run
    /// in is named after the tabs.
    fn render_query_header(&self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let closable = self.tabs.len() > 1;
        let view = cx.entity();
        let tabs: Vec<Tab> = self
            .tabs
            .tabs()
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                Tab::new(t(db_query::Text::QueryTabTitle(tab.number), cx))
                    // A run in flight in a tab nobody is looking at is
                    // otherwise invisible.
                    .when(tab.is_running(), |this| {
                        this.suffix(div().size(px(6.)).rounded_full().bg(cx.theme().primary))
                    })
                    // The only tab has no close button rather than a dead one:
                    // closing it cannot remove it, and a control that does not
                    // do what it says is worse than an absent one.
                    .when(closable, |this| {
                        let view = view.clone();
                        this.on_close(t(db_query::Text::CloseQueryTab, cx), move |window, cx| {
                            view.update(cx, |this, cx| this.close_tab(index, window, cx));
                        })
                    })
            })
            .collect();
        let target = self
            .connections
            .selected()
            .filter(|_| wide)
            .map(|profile| match profile.engine.address() {
                Address::Network => profile.database.trim(),
                Address::File => file_name(&profile.file),
            })
            .filter(|target| !target.is_empty())
            .map(|target| tag(target.to_string(), None, cx));

        pane_header(cx)
            .pl_1()
            .child(
                h_flex()
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        underline_tabs(
                            "db-query-tabs",
                            tabs,
                            self.tabs.active_index(),
                            move |index, _, cx| {
                                view.update(cx, |this, cx| this.select_tab(index, cx));
                            },
                            cx,
                        )
                        .flex_initial(),
                    )
                    .child(
                        quiet_icon("db-new-tab", AppIcon::Plus, cx)
                            .tooltip(t(db_query::Text::NewQueryTab, cx))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_tab(window, cx);
                            })),
                    )
                    .children(target),
            )
            .child(self.render_actions(wide, cx))
            .into_any_element()
    }

    /// The editor's actions. Saved queries and Save are icons with their names
    /// as tooltips, so the run actions keep their words at any width; Execute
    /// carries its chord on the button itself where there is room for it.
    fn render_actions(&self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let connected = self.active_driver().is_some();
        let running = self.tabs.active().is_some_and(|tab| tab.is_running());
        let can_explain = self
            .active_driver()
            .is_some_and(|driver| driver.capabilities().explain)
            && !running;
        let can_format = self
            .active_driver()
            .map(|driver| driver.capabilities().editor_language == "sql")
            .or_else(|| {
                self.connections
                    .selected()
                    .map(|profile| profile.engine.editor_language() == "sql")
            })
            .unwrap_or(true);
        let can_cancel = self.tabs.active().is_some_and(|tab| tab.can_cancel());
        let query_store_writable = self.query_store_writable();
        let can_save_query = query_store_writable
            && self
                .tabs
                .active()
                .is_some_and(|tab| !tab.editor.read(cx).value().trim().is_empty());
        let shortcut = Keystroke::parse(EXECUTE_SHORTCUT)
            .ok()
            .filter(|_| wide && !running);

        h_flex()
            .flex_shrink_0()
            .gap_1p5()
            .child(
                quiet_icon("db-saved-queries", AppIcon::SquareCode, cx)
                    .tooltip(t(db_query::Text::SavedQueries, cx))
                    .disabled(!query_store_writable)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_saved_queries(window, cx)),
                    ),
            )
            .child(
                quiet_icon("db-save-query", AppIcon::Save, cx)
                    .tooltip(t(db_query::Text::SaveQuery, cx))
                    .disabled(!can_save_query)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.pin_current_query(window, cx)),
                    ),
            )
            .when(can_format, |this| {
                this.child(
                    ghost("db-format", t(db_query::Text::Format, cx), false, cx)
                        .on_click(cx.listener(|this, _, window, cx| this.format(window, cx))),
                )
            })
            // Only while there is something to stop, and only when the backend
            // can really stop it: a Cancel that dropped the wait and left the
            // server working would be a lie the user cannot see through.
            .when(can_cancel, |this| {
                this.child(
                    ghost("db-cancel", t(db_query::Text::CancelQuery, cx), false, cx)
                        .text_color(cx.theme().danger)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                )
            })
            // PostgreSQL only. SQLite reports no useful plan surface, so
            // absence is more honest than a button that can never produce the
            // promised result.
            .when(can_explain, |this| {
                this.child(
                    ghost("db-explain", t(db_query::Text::Explain, cx), false, cx)
                        .on_click(cx.listener(|this, _, _, cx| this.explain(cx))),
                )
            })
            .child(
                primary(
                    "db-execute",
                    if running {
                        t(db_query::Text::Running, cx)
                    } else {
                        t(db_query::Text::Execute, cx)
                    },
                    // Disabled with no connection: there is nowhere to send a
                    // statement, and a button that fails silently teaches
                    // nothing.
                    !connected || running,
                )
                .h(px(28.))
                .when_some(shortcut, |this, stroke| this.child(shortcut_chip(stroke)))
                .on_click(cx.listener(|this, _, _, cx| this.execute(cx))),
            )
            .into_any_element()
    }

    fn render_editor(&mut self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let tab_notice = self
            .tabs
            .active()
            .and_then(|tab| tab.notice.clone().map(|text| (text, tab.notice_success)));
        let editor = self.tabs.active().map(|tab| tab.editor.clone());
        let header = self.render_query_header(wide, cx);

        v_flex()
            .size_full()
            .min_w_0()
            .child(header)
            // A message about the tab that is not its result: dodo could not
            // deliver a cancel request, or what an export did.
            .children(tab_notice.map(|(text, success)| {
                div().w_full().px_3().pt_2().child(notice(
                    if success {
                        Tone::Success
                    } else {
                        Tone::Warning
                    },
                    t(text, cx),
                    cx,
                ))
            }))
            .children(editor.map(|editor| {
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(code_editor(&editor, cx).text_size(scaled(12.5)))
            }))
            .into_any_element()
    }

    fn render_result(&mut self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let idle = QueryState::Idle;
        let query = self.tabs.active().map_or(&idle, |tab| &tab.query);
        let body = match query {
            QueryState::Idle => empty_state(
                AppIcon::Table,
                t(db_query::Text::NoResultYet, cx),
                Some(t(db_query::Text::NoResultYetHint, cx)),
                cx,
            )
            .into_any_element(),

            QueryState::Running => {
                empty_state(AppIcon::Table, t(db_query::Text::Running, cx), None, cx)
                    .into_any_element()
            }

            QueryState::Failed(failure) => {
                let statement = failure
                    .statement()
                    .map(|text| SharedString::from(text.to_string()));
                // A cancellation is not a fault. It gets the neutral empty
                // state and the Stop glyph rather than the danger tone and a
                // red triangle, because the user is the one who did it — and
                // it is still a *distinct* outcome, never a silent empty grid.
                let body = if failure.is_cancelled() {
                    empty_state(
                        AppIcon::Stop,
                        t(db_query::Text::CancelledTitle, cx),
                        Some(t(db_query::Text::CancelledHint, cx)),
                        cx,
                    )
                } else {
                    error_state(
                        t(db_catalog::Text::StatusError, cx),
                        t(failure.message(), cx),
                        cx,
                    )
                };
                body.when_some(statement, |this, statement| {
                    this.child(
                        div()
                            .max_w(px(520.))
                            .text_xs()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(cx.theme().muted_foreground)
                            .child(statement),
                    )
                })
                .into_any_element()
            }

            QueryState::Done(outcome) if !outcome.has_grid() => {
                // A statement that changed rows rather than returning them. The
                // footer already says how many; this says there is no grid on
                // purpose, rather than showing an empty one.
                empty_state(AppIcon::Table, t(db_query::Text::NoRows, cx), None, cx)
                    .into_any_element()
            }

            QueryState::Done(_) => div()
                .size_full()
                .min_w_0()
                .child(result_grid::grid(&self.table, cx))
                .into_any_element(),
        };

        let edit_notice = self.edit_notice.clone();
        let header = self.render_result_header(wide, cx);
        v_flex()
            .size_full()
            .min_w_0()
            .child(header)
            .children(edit_notice.map(|(message, success)| {
                div().w_full().px_3().py_1p5().child(notice(
                    if success {
                        Tone::Success
                    } else {
                        Tone::Warning
                    },
                    t(message, cx),
                    cx,
                ))
            }))
            .child(div().flex_1().min_h_0().min_w_0().child(body))
            .children(self.render_footer(wide, cx))
            .into_any_element()
    }

    /// The result's header bar: `Result` set as the active underline tab with
    /// the row count on a chip beside it, the way to the query history, then —
    /// once there is a result — the run time and the exports at the right.
    ///
    /// `Result` is a heading drawn *like* a tab, not a one-tab strip: there is
    /// nothing to switch to, and a tab that does nothing when clicked is a
    /// control that lies. History beside it is a button, because it opens its
    /// own dialog. The count and the time are
    /// [`Outcome::footer`](crate::state::query::Outcome::footer)'s first and
    /// last pieces; the footer keeps the rest.
    fn render_result_header(&self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let mono = theme.mono_font_family.clone();
        let outcome = match self.tabs.active().map(|tab| &tab.query) {
            Some(QueryState::Done(outcome)) => Some(outcome),
            _ => None,
        };
        let count = outcome
            .and_then(|outcome| outcome.footer().first().cloned())
            .map(|count| t(count, cx));
        let elapsed = outcome
            .filter(|_| wide)
            .map(|outcome| format!("✓ {}", format_elapsed(outcome.elapsed)));
        let exports = outcome.is_some_and(|outcome| outcome.has_grid());
        let can_export = self.can_export();

        pane_header(cx)
            .h(px(34.))
            .child(
                h_flex()
                    .h_full()
                    .min_w_0()
                    .gap_2()
                    .child(
                        h_flex()
                            .h_full()
                            .flex_shrink_0()
                            .px_0p5()
                            .gap(px(5.))
                            // The rule's own 2px, so the words stay centred.
                            .pt(px(2.))
                            .border_b_2()
                            .border_color(theme.primary)
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(scaled(12.))
                                    .font_medium()
                                    .child(t(db_query::Text::Result, cx)),
                            )
                            .when_some(count, |this, count| {
                                this.child(
                                    div()
                                        .whitespace_nowrap()
                                        .px(px(5.))
                                        .rounded_full()
                                        .bg(theme.secondary)
                                        .font_family(mono.clone())
                                        .text_size(scaled(10.))
                                        .text_color(faint(cx))
                                        .child(count),
                                )
                            }),
                    )
                    .child(
                        if wide {
                            Button::new("db-history")
                                .ghost()
                                .small()
                                .px_2()
                                .text_color(faint(cx))
                                .accessibility_label(t(db_query::Text::History, cx))
                                .child(
                                    div()
                                        .text_size(scaled(12.))
                                        .font_medium()
                                        .child(t(db_query::Text::History, cx)),
                                )
                        } else {
                            quiet_icon("db-history", AppIcon::Clock, cx)
                                .tooltip(t(db_query::Text::History, cx))
                        }
                        .on_click(cx.listener(|this, _, window, cx| this.open_history(window, cx))),
                    ),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .when_some(elapsed, |this, elapsed| {
                        this.child(
                            div()
                                .font_family(mono)
                                .text_size(scaled(11.))
                                .text_color(theme.success)
                                .child(elapsed),
                        )
                    })
                    .when(exports, |this| {
                        this.child(
                            ghost_small(
                                "db-export-csv",
                                t(db_query::Text::ExportCsv, cx),
                                !can_export,
                                cx,
                            )
                            .on_click(
                                cx.listener(|this, _, _, cx| this.export(ExportFormat::Csv, cx)),
                            ),
                        )
                        .child(
                            ghost_small(
                                "db-export-json",
                                t(db_query::Text::ExportJson, cx),
                                !can_export,
                                cx,
                            )
                            .on_click(
                                cx.listener(|this, _, _, cx| this.export(ExportFormat::Json, cx)),
                            ),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The editing actions, in the footer of whatever grid they act on — or,
    /// where nothing can be edited, the reason why, once, in place of six dead
    /// buttons.
    pub(super) fn render_edit_toolbar(&self, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let selected_cell = self.selected_cell(cx);
        let selected_row = self.selected_row(cx);
        let committing = self.is_committing();
        let (read_only, cell_error, row_error, duplicate_error, pending) = self
            .active_grid()
            .map(|(_, grid)| {
                (
                    grid.editability().reason().cloned(),
                    selected_cell.and_then(|(row, column)| grid.cell_error(row, column)),
                    selected_row.and_then(|row| grid.row_error(row)),
                    selected_row.and_then(|row| grid.duplicate_error(row)),
                    grid.pending_rows(),
                )
            })
            .unwrap_or((
                Some(crate::models::identity::ReadOnlyReason::NoColumns),
                None,
                None,
                None,
                0,
            ));
        if let Some(reason) = read_only {
            return h_flex()
                .min_w_0()
                .gap_1p5()
                .text_color(faint(cx))
                .child(Icon::new(AppIcon::Info).size(px(12.)).flex_shrink_0())
                .child(
                    div()
                        .min_w_0()
                        .text_size(scaled(11.))
                        .child(t(reason.message(), cx)),
                )
                .into_any_element();
        }
        let busy = committing.then_some(Str::from(db_query::Text::CommitRunning));
        let row_missing = || {
            selected_row
                .is_none()
                .then_some(Str::from(db_query::Text::EditSelectRow))
        };
        let cell_reason = busy.clone().or_else(|| {
            selected_cell
                .is_none()
                .then_some(Str::from(db_query::Text::EditSelectRow))
                .or_else(|| cell_error.map(Self::edit_error_text))
        });
        let row_reason = busy
            .clone()
            .or_else(row_missing)
            .or_else(|| row_error.map(Self::edit_error_text));
        let duplicate_reason = busy
            .clone()
            .or_else(row_missing)
            .or_else(|| duplicate_error.map(Self::edit_error_text));
        let add_reason = busy.clone();
        let pending_reason =
            busy.or_else(|| (pending == 0).then_some(Str::from(db_query::Text::EditNoPending)));

        // An action that cannot run now is disabled and says why on hover, and
        // in a narrow window gives its place to the rows.
        let action = |id: &'static str, label: db_query::Text, reason: Option<Str>| {
            (wide || reason.is_none()).then(|| {
                ghost_small(id, t(label, cx), reason.is_some(), cx)
                    .when_some(reason, |button, reason| button.tooltip(t(reason, cx)))
            })
        };

        h_flex()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap_1()
            .children((pending > 0).then(|| {
                div()
                    .mr_1()
                    .text_size(scaled(11.))
                    .text_color(cx.theme().warning)
                    .child(t(db_query::Text::PendingChanges(pending), cx))
            }))
            .children(
                action("db-edit-cell", db_query::Text::EditCell, cell_reason).map(|button| {
                    button.on_click(cx.listener(|this, _, window, cx| {
                        if let Some((row, column)) = this.selected_cell(cx) {
                            this.open_cell_editor(row, column, window, cx);
                        }
                    }))
                }),
            )
            .children(
                action("db-add-row", db_query::Text::AddRow, add_reason).map(|button| {
                    button
                        .on_click(cx.listener(|this, _, window, cx| this.open_add_row(window, cx)))
                }),
            )
            .children(
                action(
                    "db-duplicate-row",
                    db_query::Text::DuplicateRow,
                    duplicate_reason,
                )
                .map(|button| {
                    button.on_click(
                        cx.listener(|this, _, window, cx| this.open_duplicate_row(window, cx)),
                    )
                }),
            )
            .children({
                let enabled = row_reason.is_none();
                action("db-delete-row", db_query::Text::DeleteRow, row_reason).map(|button| {
                    button
                        .when(enabled, |this| this.text_color(cx.theme().danger))
                        .on_click(cx.listener(|this, _, _, cx| this.delete_selected_row(cx)))
                })
            })
            .children(
                action(
                    "db-rollback",
                    db_query::Text::Rollback,
                    pending_reason.clone(),
                )
                .map(|button| {
                    button.on_click(cx.listener(|this, _, _, cx| this.rollback_edits(cx)))
                }),
            )
            .when(wide || pending_reason.is_none(), |this| {
                this.child(
                    primary(
                        "db-commit",
                        t(db_query::Text::Commit, cx),
                        pending_reason.is_some(),
                    )
                    .h(px(24.))
                    .px(px(9.))
                    .when_some(pending_reason, |button, reason| {
                        button.tooltip(t(reason, cx))
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.open_commit(window, cx))),
                )
            })
            .into_any_element()
    }

    /// The footer, or nothing when there is no result to describe: the
    /// statement the rows came from, and — when the budget stopped the read or
    /// shortened a cell — that, in as many words. The row count and the time
    /// moved up into the header.
    fn render_footer(&self, wide: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let QueryState::Done(outcome) = &self.tabs.active()?.query else {
            return None;
        };

        // `footer()`'s first piece is the count and its last the time, both in
        // the header now; what is between them is what the read left out.
        let parts = outcome.footer();
        let notes = parts.get(1..parts.len().saturating_sub(1)).unwrap_or(&[]);
        let notes = (!notes.is_empty()).then(|| {
            SharedString::from(
                notes
                    .iter()
                    .map(|part| t(part.clone(), cx).to_string())
                    .collect::<Vec<_>>()
                    .join(" · "),
            )
        });

        Some(
            v_flex()
                .w_full()
                .flex_shrink_0()
                .bg(surface(cx))
                .border_t_1()
                .border_color(cx.theme().border)
                .text_size(scaled(11.))
                .when_some(notes, |this, notes| {
                    this.child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .px_3()
                            .pt_1p5()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(notes),
                            )
                            .when(outcome.truncated, |this| {
                                // The truncation notice is repeated in the
                                // warning tone rather than only in the run-on
                                // summary: it is the one thing in the footer a
                                // user must not skim past.
                                this.child(div().flex_1().min_w_0().child(notice(
                                    Tone::Warning,
                                    t(
                                        db_query::Text::FooterTruncated(outcome.grid.rows().len()),
                                        cx,
                                    ),
                                    cx,
                                )))
                            }),
                    )
                })
                // The statement the result came from, so a buffer of several
                // says which one produced these rows, and what can be done to
                // them. The actions wrap under it in a narrow pane.
                .child(
                    h_flex()
                        .w_full()
                        .min_h(px(34.))
                        .flex_wrap()
                        .justify_between()
                        .gap_x_3()
                        .gap_y_1()
                        .px_3()
                        .py_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(140.))
                                .truncate()
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_color(faint(cx))
                                .child(SharedString::from(
                                    outcome
                                        .statement
                                        .split_whitespace()
                                        .collect::<Vec<_>>()
                                        .join(" "),
                                )),
                        )
                        .children(
                            outcome
                                .has_grid()
                                .then(|| div().min_w_0().child(self.render_edit_toolbar(wide, cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// The narrowest window with room beside the connections panel for what can also
/// be read elsewhere: the database's name, the Execute button's shortcut, the
/// run time, and the editing actions that cannot run right now.
const WIDE_VIEWPORT: Pixels = px(900.);

/// An icon-only action in a pane header, quiet until hovered.
fn quiet_icon(id: &'static str, icon: AppIcon, cx: &App) -> Button {
    Button::new(id)
        .ghost()
        .xsmall()
        .icon(icon)
        .text_color(faint(cx))
}

/// A database file's own name, which is what a person calls it.
fn file_name(path: &str) -> &str {
    path.trim().rsplit(['/', '\\']).next().unwrap_or_default()
}
