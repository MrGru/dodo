//! The response half: the response tabs with the outcome inline beside them,
//! and the body.

use std::time::Duration;

use dodo_ui::{Tab, faint, ghost_small, scaled, segmented, surface, tag, underline_tabs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, div, px, relative,
};

use crate::app_icon::AppIcon;
use crate::components::empty_state::empty_state;
use crate::components::status_tag::status_tag;
use crate::i18n::{Str, api_response, api_scripts, t};
use crate::models::exchange::{BodyKind, StatusClass, format_duration, format_size};
use crate::models::json_tree::{RowContent, RowLabel, ScalarKind};
use crate::services::http::cookies::{Cookie, cookies_from_headers};
use crate::state::response::{BodyView, Outcome, ResponseTab};
use crate::state::tab::RequestTabState;
use crate::views::explorer::ApiExplorer;
use crate::views::request_tabs::TAB_STRIP_HEIGHT;

impl ApiExplorer {
    /// The response column.
    ///
    /// `side_by_side` is the explorer's layout decision. Beside the request the
    /// column has the window's full height, so it never collapses and offers
    /// no collapse control; stacked under the request, the collapse control is
    /// what gives the request the height back.
    pub(super) fn render_response_viewer(
        &self,
        side_by_side: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let Some(tab) = self.active_tab().cloned() else {
            return div().size_full().into_any_element();
        };

        let state = tab.read(cx);
        let collapsed = state.response.collapsed && !side_by_side;
        let body_controls =
            state.response.active_tab == ResponseTab::Body && state.response.exchange().is_some();

        v_flex()
            .size_full()
            // Same reason as `render_request_editor`: without `min_w_0` a wide
            // pane widens the whole column instead of being bounded by it.
            .min_w_0()
            .child(self.response_header(&tab, side_by_side, cx))
            .when(!collapsed, |this| {
                // The pane first: drawing Tree is what parses it, and the
                // footer says which of the two it is under.
                this.child(div().flex_1().min_h_0().child(self.response_pane(&tab, cx)))
                    .when(body_controls, |this| {
                        this.child(self.response_body_footer(&tab, cx))
                    })
            })
            .into_any_element()
    }

    /// The response tabs, with the outcome inline on the right of the same
    /// row: status, time and size, the redesign's depth cue that this column
    /// is the answer to the one beside it.
    fn response_header(
        &self,
        tab: &Entity<RequestTabState>,
        side_by_side: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let collapsed = tab.read(cx).response.collapsed;
        let toggle_tab = tab.clone();

        h_flex()
            .w_full()
            .min_w_0()
            .h(px(TAB_STRIP_HEIGHT))
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_3()
            .bg(surface(cx))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(self.response_tabs(tab, cx))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .child(self.response_summary(tab, cx)),
            )
            .when(!side_by_side, |this| {
                this.child(
                    Button::new("toggle-response")
                        .flex_shrink_0()
                        .ghost()
                        .xsmall()
                        .icon(AppIcon::PanelBottom)
                        .tooltip(t(
                            if collapsed {
                                api_response::Text::ExpandResponse
                            } else {
                                api_response::Text::CollapseResponse
                            },
                            cx,
                        ))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            toggle_tab.update(cx, |state, cx| {
                                state.response.collapsed = !state.response.collapsed;
                                cx.notify();
                            });
                            cx.notify();
                        })),
                )
            })
    }

    /// What the last send came to, as inline tags. Nothing before the first
    /// send: the pane below already says there is no response yet.
    fn response_summary(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match &tab.read(cx).response.outcome {
            Outcome::Idle => div().into_any_element(),
            Outcome::InFlight => div()
                .text_size(scaled(11.))
                .text_color(faint(cx))
                .child(t(api_response::Text::Sending, cx))
                .into_any_element(),
            Outcome::Failed(_) => tag(
                t(api_response::Text::RequestFailed, cx),
                Some(cx.theme().danger),
                cx,
            )
            .into_any_element(),
            // Copied out by value: `exchange` borrows from the tab, which
            // borrows `cx`, and the summary needs `cx` again.
            Outcome::Received(exchange) => {
                let (status, reason, class, elapsed, size) = (
                    exchange.status,
                    exchange.reason.clone(),
                    exchange.status_class(),
                    exchange.elapsed,
                    exchange.size_bytes,
                );
                Self::received_summary(status, &reason, class, elapsed, size, cx)
            }
        }
    }

    /// `200 OK` in its class colour, then `42 ms · 1.4 KB`. The class caption
    /// the old status row spelled out is the tag's tooltip.
    fn received_summary(
        status: u16,
        reason: &str,
        class: StatusClass,
        elapsed: Duration,
        size_bytes: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let caption = t(class.label(), cx);

        h_flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .id("response-status")
                    .child(status_tag(status, reason, class, cx))
                    .tooltip(move |window, cx| Tooltip::new(caption.clone()).build(window, cx)),
            )
            .child(
                div()
                    .whitespace_nowrap()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(scaled(11.))
                    .text_color(faint(cx))
                    .child(format!(
                        "{} · {}",
                        format_duration(elapsed),
                        format_size(size_bytes)
                    )),
            )
            .into_any_element()
    }

    /// The tab strip. It gets the header's leftover width and scrolls its own
    /// tabs when there is not enough of it, so a narrow column can never push
    /// the status tag off the edge.
    fn response_tabs(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = tab.read(cx);
        let active = state.response.active_tab;
        let header_count = state.response.header_count();
        let console_errors = state.response.console.unread_errors();
        let tests = state.response.test_summary();
        let selected = ResponseTab::ALL
            .iter()
            .position(|candidate| *candidate == active)
            .unwrap_or(0);

        let tabs = ResponseTab::ALL.map(|pane| {
            let tab = Tab::new(t(pane.label(), cx));
            match (pane, tests) {
                (ResponseTab::Headers, _) if header_count > 0 => {
                    tab.count(Some(header_count.to_string()))
                }
                // Passed over total, in the colour of the worst outcome — one
                // fraction reads better than a green/red pair in a strip that
                // already has to fit five tabs plus the status tag.
                (ResponseTab::Tests, Some(summary)) => {
                    let tone = if summary.all_passed() {
                        cx.theme().success
                    } else if summary.failed > 0 {
                        cx.theme().danger
                    } else {
                        cx.theme().warning
                    };
                    tab.status(summary.badge(), tone)
                }
                // Errors a script logged while the user was looking at another
                // pane. Cleared by opening the Console, not by the next send.
                (ResponseTab::Console, _) if console_errors > 0 => {
                    tab.status(console_errors.to_string(), cx.theme().danger)
                }
                _ => tab,
            }
        });
        let (view, switch_tab) = (cx.entity(), tab.clone());

        underline_tabs(
            "response-panes",
            tabs,
            selected,
            move |index, _, cx| {
                let pane = ResponseTab::ALL[index];
                switch_tab.update(cx, |state, cx| {
                    state.response.active_tab = pane;
                    if pane == ResponseTab::Console {
                        state.response.console.mark_read();
                    }
                    cx.notify();
                });
                view.update(cx, |_, cx| cx.notify());
            },
            cx,
        )
    }

    /// The Body tab's one strip, under the body so the document starts where
    /// the tabs end: how it is shown, how much of it, and what to do with it.
    ///
    /// The line range states exactly what is on screen and what is not, so a
    /// capped render is never a silent one.
    fn response_body_footer(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let response = &tab.read(cx).response;
        let exchange = response.exchange();
        let kind = exchange.map_or(BodyKind::Text, |exchange| exchange.kind);
        let truncated = exchange.is_some_and(|exchange| exchange.truncated);
        let body_view = response.body_view;
        let tree = response.shows_tree();
        let total = response.total_lines;
        let shown = response.visible_lines.min(total);
        let has_more = response.has_more_lines() && !tree;
        let more_tab = tab.clone();

        h_flex()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .gap_2()
            .px_3()
            .py(px(6.))
            .bg(surface(cx))
            .border_t_1()
            .border_color(cx.theme().border)
            .text_size(scaled(11.))
            .text_color(faint(cx))
            .child(self.body_modes(tab, body_view, kind, cx))
            .child(div().flex_1().min_w_0().truncate().when(!tree, |this| {
                this.child(t(api_response::Text::LineRange { shown, total }, cx))
            }))
            .when(truncated, |this| {
                this.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(cx.theme().warning)
                        .child(t(api_scripts::Text::BodyTruncated, cx)),
                )
            })
            .when(has_more, |this| {
                this.child(
                    ghost_small(
                        "load-more-lines",
                        t(api_response::Text::LoadMoreLines, cx),
                        false,
                        cx,
                    )
                    .on_click(cx.listener(move |_, _, window, cx| {
                        more_tab.update(cx, |state, cx| {
                            state.response.show_more_lines();
                            state.refresh_body(window, cx);
                            cx.notify();
                        });
                        cx.notify();
                    })),
                )
            })
            .child(self.body_actions(tab, cx))
    }

    /// Pretty / Raw, plus Preview for HTML and Tree for JSON. A mode that only
    /// makes sense for one kind of body is offered only for that kind.
    fn body_modes(
        &self,
        tab: &Entity<RequestTabState>,
        current: BodyView,
        kind: BodyKind,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut modes = vec![
            (BodyView::Pretty, api_response::Text::BodyPretty),
            (BodyView::Raw, api_response::Text::BodyRaw),
        ];
        match kind {
            BodyKind::Html => modes.push((BodyView::Preview, api_response::Text::BodyPreview)),
            BodyKind::Json => modes.push((BodyView::Tree, api_response::Text::BodyTree)),
            _ => {}
        }
        let selected = modes
            .iter()
            .position(|(mode, _)| *mode == current)
            .unwrap_or(0);
        let labels: Vec<_> = modes
            .iter()
            .map(|(_, label)| (t(label.clone(), cx), None))
            .collect();
        let (view, tab) = (cx.entity(), tab.clone());

        segmented(
            "response-body-mode",
            labels,
            selected,
            move |index, window, cx| {
                let mode = modes[index].0;
                tab.update(cx, |state, cx| {
                    state.response.body_view = mode;
                    // Tree renders its own element; every other mode fills the
                    // shared editor.
                    if mode != BodyView::Tree {
                        state.refresh_body(window, cx);
                    }
                    cx.notify();
                });
                view.update(cx, |_, cx| cx.notify());
            },
            cx,
        )
    }

    /// Copy and Save-to-file.
    fn body_actions(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let copy_tab = tab.clone();

        h_flex()
            .flex_shrink_0()
            .child(
                Button::new("body-copy")
                    .ghost()
                    .xsmall()
                    .icon(AppIcon::Copy)
                    .text_color(faint(cx))
                    .tooltip(t(api_scripts::Text::Copy, cx))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        // Copies the whole body, not just the windowed part —
                        // the window is a rendering limit, not a data limit.
                        let body = copy_tab
                            .read(cx)
                            .response
                            .exchange()
                            .map(|exchange| exchange.body.clone());
                        if let Some(body) = body {
                            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(body));
                        }
                    })),
            )
            .child(
                Button::new("body-save-file")
                    .ghost()
                    .xsmall()
                    .icon(AppIcon::Save)
                    .text_color(faint(cx))
                    .tooltip(t(api_response::Text::SaveToFile, cx))
                    .on_click(cx.listener(|this, _, _, cx| this.save_body_to_file(cx))),
            )
    }

    fn response_pane(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = tab.read(cx);

        // A failure replaces the whole pane: there are no headers or body to
        // show, and the reason is the only useful thing on screen.
        if let Outcome::Failed(error) = &state.response.outcome {
            return self.error_banner(error.clone(), cx).into_any_element();
        }

        let pane = state.response.active_tab;
        // The Console is the one tab worth showing with no exchange: a
        // pre-request script that failed produced no response at all, and its
        // output is the only account of why.
        if state.response.exchange().is_none() && !pane.shows_without_a_response() {
            return empty_state(
                AppIcon::Send,
                t(api_response::Text::NoResponseYet, cx),
                Some(t(api_response::Text::NoResponseHint, cx)),
                cx,
            )
            .into_any_element();
        }

        // Read before the immutable borrow of `cx` is needed mutably below.
        // Every response tab renders something real now; the placeholder branch
        // that used to stand here is gone with the last of them.
        let body_view = state.response.body_view;

        match pane {
            ResponseTab::Headers => self.headers_pane(tab, cx).into_any_element(),
            ResponseTab::Cookies => self.cookies_pane(tab, cx).into_any_element(),
            ResponseTab::Tests => self.tests_pane(tab, cx),
            ResponseTab::Console => self.console_pane(tab, cx),
            // Body is the default pane. In Tree mode it renders the parsed JSON
            // tree; every other mode renders through the shared editor.
            _ => {
                if body_view == BodyView::Tree {
                    self.json_tree_pane(tab, cx).into_any_element()
                } else {
                    self.body_pane(tab, cx).into_any_element()
                }
            }
        }
    }

    /// The same calm banner the other tools use for errors.
    fn error_banner(&self, error: Str, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_3().child(
            div()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(cx.theme().danger)
                .bg(cx.theme().danger.opacity(0.1))
                .text_color(cx.theme().danger)
                .text_sm()
                .px_3()
                .py_2()
                .child(t(error, cx)),
        )
    }

    fn body_pane(&self, tab: &Entity<RequestTabState>, cx: &mut Context<Self>) -> impl IntoElement {
        let state = tab.read(cx);
        let body = state.response.body.clone();
        // The HTML preview is honestly a text rendering, not a real page; the
        // note says so at the top of the pane.
        let preview_note = state.response.body_view == BodyView::Preview
            && state
                .response
                .exchange()
                .is_some_and(|exchange| exchange.kind == BodyKind::Html);
        v_flex()
            .size_full()
            .when(preview_note, |this| {
                this.child(
                    div()
                        .w_full()
                        .px_3()
                        .py_1p5()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .bg(cx.theme().muted.opacity(0.4))
                        .child(t(api_response::Text::HtmlPreviewNote, cx)),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(dodo_ui::code_editor(&body, cx)),
            )
    }

    /// The JSON tree view: an expand/collapse outline of the parsed body.
    ///
    /// The tree is parsed once and cached on the response state; rendering asks
    /// only for the visible rows, so a large document costs a screenful of
    /// elements, not one per node. Deep nodes start collapsed.
    fn json_tree_pane(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let source = tab
            .read(cx)
            .response
            .exchange()
            .map(|exchange| exchange.body.clone())
            .unwrap_or_default();

        // Build the tree lazily and read out its visible rows in one update.
        // A body that is not JSON, or is a bare scalar with no tree worth
        // showing, falls back to the plain text body.
        let visible = tab.update(cx, |state, _| {
            state
                .response
                .json_tree(&source)
                .and_then(|tree| tree.is_expandable().then(|| tree.visible_rows()))
        });

        let Some(visible) = visible else {
            return self.body_pane(tab, cx).into_any_element();
        };

        let truncated = visible.truncated;

        // Built eagerly so the row elements do not keep `cx` borrowed as a lazy
        // iterator would.
        let mut row_elements: Vec<gpui_kit::AnyElement> = Vec::new();
        for (index, row) in visible.rows.into_iter().enumerate() {
            row_elements.push(
                self.json_tree_row(tab, &source, index, row, cx)
                    .into_any_element(),
            );
        }

        v_flex()
            .size_full()
            .child(
                div()
                    .id("json-tree")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .p_1()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(scaled(12.))
                    .children(row_elements),
            )
            .when(truncated, |this| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_1()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(t(
                            api_response::Text::JsonTreeTruncated(
                                crate::models::json_tree::ROW_BUDGET,
                            ),
                            cx,
                        )),
                )
            })
            .into_any_element()
    }

    /// One line of the JSON tree: a disclosure control for containers, the key,
    /// and the value (or a bracket-and-count for a collapsed container).
    fn json_tree_row(
        &self,
        tab: &Entity<RequestTabState>,
        source: &str,
        index: usize,
        row: crate::models::json_tree::JsonRow,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab = tab.clone();
        let indent = px(4. + row.depth as f32 * 14.);

        let key_element = match &row.label {
            RowLabel::Root => div().into_any_element(),
            RowLabel::Index(i) => div()
                .flex_shrink_0()
                .text_color(cx.theme().muted_foreground)
                .child(format!("{i}:"))
                .into_any_element(),
            RowLabel::Field(name) => div()
                .flex_shrink_0()
                .text_color(cx.theme().info)
                .child(format!("{name}:"))
                .into_any_element(),
        };

        let (disclosure, value_element) = match row.content {
            RowContent::Scalar { text, kind } => (
                div().w(px(16.)).flex_shrink_0().into_any_element(),
                div()
                    .min_w_0()
                    .text_color(scalar_color(kind, cx))
                    .child(scalar_text(&text, kind))
                    .into_any_element(),
            ),
            RowContent::Container {
                open,
                close,
                count,
                expanded,
            } => {
                let path = row.path.clone();
                let source = source.to_string();
                let toggle = Button::new(("json-toggle", index))
                    .ghost()
                    .xsmall()
                    .icon(if expanded {
                        AppIcon::ChevronDown
                    } else {
                        AppIcon::ChevronRight
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let source = source.clone();
                        let path = path.clone();
                        tab.update(cx, |state, cx| {
                            if let Some(tree) = state.response.json_tree(&source) {
                                tree.toggle(&path);
                                cx.notify();
                            }
                        });
                        cx.notify();
                    }))
                    .into_any_element();
                let summary = if expanded {
                    format!("{open}")
                } else {
                    format!("{open} … {close} {count}")
                };
                (
                    toggle,
                    div()
                        .min_w_0()
                        .text_color(cx.theme().muted_foreground)
                        .child(summary)
                        .into_any_element(),
                )
            }
        };

        h_flex()
            .w_full()
            .items_center()
            .gap_1()
            .pl(indent)
            .pr_2()
            .py(px(1.))
            .child(disclosure)
            .child(key_element)
            .child(value_element)
    }

    /// The Cookies pane: the `Set-Cookie` headers parsed into name, value and
    /// attributes.
    fn cookies_pane(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cookies = tab
            .read(cx)
            .response
            .exchange()
            .map(|exchange| cookies_from_headers(&exchange.headers))
            .unwrap_or_default();

        if cookies.is_empty() {
            return empty_state(
                AppIcon::File,
                t(api_response::Text::NoCookies, cx),
                Some(t(api_response::Text::NoCookiesHint, cx)),
                cx,
            )
            .into_any_element();
        }

        let rows: Vec<_> = cookies
            .into_iter()
            .map(|cookie| cookie_row(cookie, cx))
            .collect();

        div()
            .id("response-cookies")
            .size_full()
            .overflow_y_scroll()
            .child(v_flex().w_full().children(rows))
            .into_any_element()
    }

    fn headers_pane(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = tab.read(cx);
        let headers = state
            .response
            .exchange()
            .map(|exchange| exchange.headers.clone())
            .unwrap_or_default();

        div()
            .id("response-headers")
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .w_full()
                    .children(headers.into_iter().map(|(name, value)| {
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap_3()
                            .px_3()
                            .py_1p5()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .text_size(scaled(11.5))
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(div().w(relative(0.36)).flex_shrink_0().child(name))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(value),
                            )
                    })),
            )
    }
}

/// The theme colour a scalar is drawn in, by type, matching the code editor's
/// own JSON highlighting closely enough to read as the same document.
fn scalar_color(kind: ScalarKind, cx: &Context<ApiExplorer>) -> gpui_kit::Hsla {
    match kind {
        ScalarKind::String => cx.theme().success,
        ScalarKind::Number => cx.theme().info,
        ScalarKind::Bool => cx.theme().warning,
        ScalarKind::Null => cx.theme().muted_foreground,
    }
}

/// A scalar as it reads in the tree: strings quoted, everything else bare.
fn scalar_text(text: &str, kind: ScalarKind) -> String {
    match kind {
        ScalarKind::String => format!("\"{text}\""),
        _ => text.to_string(),
    }
}

/// One cookie: its `name = value`, then its attributes as small tags.
fn cookie_row(cookie: Cookie, cx: &Context<ApiExplorer>) -> impl IntoElement {
    let attributes = cookie.attributes;
    v_flex()
        .w_full()
        .gap_1()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .gap_1()
                .text_xs()
                .font_family(cx.theme().mono_font_family.clone())
                .child(div().flex_shrink_0().font_bold().child(cookie.name.clone()))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(cx.theme().muted_foreground)
                        .child("="),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(cookie.value.clone()),
                ),
        )
        .when(!attributes.is_empty(), |this| {
            this.child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_1()
                    .children(attributes.into_iter().map(|attribute| {
                        let text = match attribute.value {
                            Some(value) => format!("{}={value}", attribute.name),
                            None => attribute.name,
                        };
                        tag(text, None, cx)
                    })),
            )
        })
}
