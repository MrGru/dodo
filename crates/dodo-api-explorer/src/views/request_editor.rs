//! The request bar and the Params / Headers / Body / Auth / Scripts tabs.

use dodo_ui::{Tab, faint, primary, scaled, shortcut_chip, surface, track, underline_tabs};
use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, Focusable as _, IntoElement, Keystroke, ParentElement as _, Pixels,
    Styled as _, Window, div, px,
};

use crate::SEND_SHORTCUT;
use crate::app_icon::AppIcon;
use crate::components::key_value_table::key_value_table;
use crate::i18n::{api_explorer, t};
use crate::models::method::HttpMethod;
use crate::state::request::{RequestTab, RowTable};
use crate::state::tab::RequestTabState;
use crate::views::explorer::ApiExplorer;
use crate::views::request_tabs::TAB_STRIP_HEIGHT;

/// Height of the request row's bezel and Send button, the redesign's 34px.
const BAR_HEIGHT: f32 = 34.;

/// The narrowest window whose Send button spells out its shortcut.
const SHORTCUT_MIN_VIEWPORT: Pixels = px(900.);

impl ApiExplorer {
    /// The request column: its tab strip over the tab in front. The request
    /// bar is not part of it — it spans both columns above the split, see
    /// [`ApiExplorer::request_bar`].
    pub(super) fn render_request_editor(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(tab) = self.active_tab().cloned() else {
            return div().size_full().into_any_element();
        };

        v_flex()
            .size_full()
            // `min_w_0` is what stops a wide tab pane from *widening the
            // column*: a flex item defaults to `min-width: auto`, so without it
            // the pane's content size wins over the split's allocation and
            // pushes the response column off the right of the window. The
            // Scripts tab is where that shows up first, because its notice is
            // the widest text in the editor.
            .min_w_0()
            .child(self.request_tab_bar(&tab, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.request_pane(&tab, cx)),
            )
            .into_any_element()
    }

    /// The one request row: [method | URL] · environment · code generation ·
    /// save · Send.
    ///
    /// Method and URL share one bezel, the way the redesign draws them, so the
    /// URL field gives up its own border and the bezel shows the focus ring in
    /// its place.
    pub(super) fn request_bar(
        &self,
        tab: &Entity<RequestTabState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let state = tab.read(cx);
        let in_flight = state.response.is_in_flight();
        let url = state.request.url.clone();
        let url_focused = url.read(cx).focus_handle(cx).is_focused(window);
        // Told once there is room to tell it: a narrow row needs the width for
        // the URL.
        let shortcut = Keystroke::parse(SEND_SHORTCUT)
            .ok()
            .filter(|_| window.viewport_size().width >= SHORTCUT_MIN_VIEWPORT);

        h_flex()
            .w_full()
            .min_w_0()
            .items_center()
            .gap_2()
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                // The bezel is the only element that grows. Its floor keeps a
                // usable stretch of URL at a narrow window; past it the
                // environment picker truncates instead.
                h_flex()
                    .flex_1()
                    .min_w(px(120.))
                    .h(px(BAR_HEIGHT))
                    .items_center()
                    .overflow_hidden()
                    .rounded(cx.theme().radius + px(1.))
                    .border_1()
                    .border_color(if url_focused {
                        cx.theme().ring
                    } else {
                        cx.theme().input
                    })
                    .bg(track(cx))
                    .child(
                        div()
                            .h_full()
                            .flex_shrink_0()
                            .border_r_1()
                            .border_color(cx.theme().border)
                            .bg(tab.read(cx).request.method.color(cx).opacity(0.13))
                            .child(self.method_picker(tab, cx)),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&url)
                                .appearance(false)
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_size(scaled(12.))
                                .w_full(),
                        ),
                    ),
            )
            .child(
                // Shrinks (flex's default) once the bezel is at its floor.
                div().min_w_0().child(self.environment_picker(cx)),
            )
            .child(
                Button::new("generate-code")
                    .flex_shrink_0()
                    .ghost()
                    .icon(AppIcon::SquareCode)
                    .text_color(faint(cx))
                    .tooltip(t(api_explorer::Text::GenerateCode, cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_generate_code(window, cx);
                    })),
            )
            .child(div().flex_shrink_0().child(self.save_button(tab, cx)))
            .child(
                primary("send-request", t(api_explorer::Text::Send, cx), in_flight)
                    .flex_shrink_0()
                    .h(px(BAR_HEIGHT))
                    // The chord rides on the button itself, the way the
                    // redesign shows it, rather than only in a tooltip: bare
                    // `Kbd` text (so it takes the button's own foreground) on
                    // a translucent chip that reads on any accent.
                    .when_some(shortcut.filter(|_| !in_flight), |this, stroke| {
                        this.child(shortcut_chip(stroke))
                    })
                    .loading(in_flight)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.send_active(window, cx);
                    })),
            )
            .into_any_element()
    }

    /// The colour-coded method dropdown.
    ///
    /// A `Popover` rather than a `Select`, because `Select` renders its trigger
    /// from a plain string and cannot colour it, and a `PopupMenu` would need
    /// nine separate actions to carry the choice.
    ///
    /// # Text size
    ///
    /// Both halves state their size rather than inheriting one. A `Button`
    /// picks its text size from its `Size` (`button_text_size` in the library's
    /// `styled.rs`), so the default `Medium` renders `text_base` — and a
    /// nine-row popup of 16px bold tokens reads as a list of headings rather
    /// than a menu. `small()` puts the rows at a menu height, and the mono
    /// 11.5px on the label is what makes the popup and the trigger agree.
    fn method_picker(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let method = tab.read(cx).request.method;

        let rows = HttpMethod::ALL.map(|candidate| {
            let tab = tab.clone();
            Button::new(("method-option", candidate as usize))
                .ghost()
                .small()
                .w_full()
                .justify_start()
                .selected(candidate == method)
                .child(
                    // `w_full` on the label rather than only `justify_start` on
                    // the button: the button centres its child slot, so without
                    // this the nine tokens sit down the middle of the popup and
                    // read as a heading list rather than a menu.
                    div()
                        .w_full()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_size(scaled(11.5))
                        .font_bold()
                        .text_color(candidate.color(cx))
                        .child(candidate.as_str()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    tab.update(cx, |state, cx| {
                        state.request.method = candidate;
                        state.request.dirty = true;
                        cx.notify();
                    });
                    this.method_menu_open = false;
                    cx.notify();
                }))
        });

        Popover::new("method-picker")
            .open(self.method_menu_open)
            .on_open_change(cx.listener(|this, open, _, cx| {
                this.method_menu_open = *open;
                cx.notify();
            }))
            .trigger(
                // The bezel's left segment: ghost so the segment's own fill
                // shows, full height so the whole segment is the hit area.
                Button::new("method-trigger")
                    .ghost()
                    .small()
                    // Stated, not `h_full`: the popover's own wrapper is
                    // content-sized. The bezel's height inside its border.
                    .h(px(BAR_HEIGHT - 2.))
                    .rounded(ButtonRounded::None)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(scaled(11.5))
                                    .font_bold()
                                    .text_color(method.color(cx))
                                    .child(method.as_str()),
                            )
                            .child(
                                Icon::new(AppIcon::ChevronDown)
                                    .size(px(10.))
                                    .text_color(faint(cx)),
                            ),
                    ),
            )
            .p_1()
            .w(px(132.))
            .children(rows)
    }

    /// Names the request and saves it into a collection, clearing the unsaved
    /// dot.
    ///
    /// The request is stored through the `CollectionStore` (disk-backed), so it
    /// survives a restart; reopening it from the Collections panel restores the
    /// full request state.
    fn save_button(
        &self,
        _tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let name_input = self.name_input.clone();
        let confirm_input = self.name_input.clone();

        Popover::new("save-request")
            .open(self.save_menu_open)
            .on_open_change(cx.listener(|this, open, window, cx| {
                this.save_menu_open = *open;
                if *open {
                    // Open with the current name, so naming twice edits rather
                    // than retypes.
                    let current = this
                        .active_tab()
                        .map(|tab| tab.read(cx).request.display_name(cx))
                        .unwrap_or_default();
                    this.name_input.update(cx, |state, cx| {
                        state.set_value(current, window, cx);
                    });
                }
                cx.notify();
            }))
            .trigger(
                Button::new("save-request-trigger")
                    .ghost()
                    .icon(AppIcon::Save)
                    .text_color(faint(cx))
                    .tooltip(t(api_explorer::Text::NameRequest, cx)),
            )
            .w(px(260.))
            .child(
                v_flex()
                    .gap_2()
                    .p_1()
                    .child(
                        div()
                            .text_xs()
                            .font_bold()
                            .child(t(api_explorer::Text::NameRequest, cx)),
                    )
                    .child(Input::new(&name_input).small())
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(t(api_explorer::Text::SaveToCollectionNote, cx)),
                    )
                    .child(
                        Button::new("save-request-confirm")
                            .primary()
                            .small()
                            .label(t(api_explorer::Text::SaveName, cx))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let name = confirm_input.read(cx).value().to_string();
                                this.save_active_request(name, cx);
                                this.save_menu_open = false;
                                cx.notify();
                            })),
                    ),
            )
    }

    /// Params / Headers / Body / Auth / Scripts, each table's tab counting the
    /// rows that will be sent.
    fn request_tab_bar(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let request = &tab.read(cx).request;
        let selected = RequestTab::ALL
            .iter()
            .position(|candidate| *candidate == request.active_tab)
            .unwrap_or(0);
        let tabs = RequestTab::ALL.map(|pane| {
            let table = match pane {
                RequestTab::Params => Some(RowTable::Params),
                RequestTab::Headers => Some(RowTable::Headers),
                RequestTab::Body if request.body_type.is_form() => Some(RowTable::BodyFields),
                _ => None,
            };
            let count = table
                .map(|table| request.active_rows(table, cx))
                .filter(|count| *count > 0);
            Tab::new(t(pane.label(), cx)).count(count.map(|count| count.to_string()))
        });
        let (view, tab) = (cx.entity(), tab.clone());

        h_flex()
            .w_full()
            .min_w_0()
            .h(px(TAB_STRIP_HEIGHT))
            .flex_shrink_0()
            .px_3()
            .bg(surface(cx))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(underline_tabs(
                "request-panes",
                tabs,
                selected,
                move |index, _, cx| {
                    tab.update(cx, |state, cx| {
                        state.request.active_tab = RequestTab::ALL[index];
                        cx.notify();
                    });
                    view.update(cx, |_, cx| cx.notify());
                },
                cx,
            ))
    }

    /// Dispatches to the tab in front. Every request tab is implemented as of
    /// phase 2, so there is no placeholder branch left here — the two controls
    /// that are still deferred (a binary body, OAuth 2.0) say so where they
    /// are, inside their own tab.
    fn request_pane(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match tab.read(cx).request.active_tab {
            // Only the multipart form body has typed rows; a query parameter
            // and a header are always text.
            RequestTab::Params => {
                key_value_table(RowTable::Params, false, tab, cx).into_any_element()
            }
            RequestTab::Headers => {
                key_value_table(RowTable::Headers, false, tab, cx).into_any_element()
            }
            RequestTab::Body => self.request_body_pane(tab, cx),
            RequestTab::Auth => self.request_auth_pane(tab, cx),
            RequestTab::Scripts => self.request_scripts_pane(tab, cx),
        }
    }
}
