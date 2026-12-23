//! The strip of open requests above the request row.
//!
//! Each tab shows its method in the method's colour, the request's name, an
//! unsaved dot, and a close button; the `+` at the end opens another. The
//! button at the start hides the panel to its left and brings it back.

use dodo_ui::{Tab, faint, scaled, surface, underline_tabs};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Context, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};

use crate::app_icon::AppIcon;
use crate::i18n::{api_collections, api_explorer, t};
use crate::views::explorer::ApiExplorer;

/// The height of every tab strip in this tool, so the request's and the
/// response's rules meet.
pub(super) const TAB_STRIP_HEIGHT: f32 = 34.;

impl ApiExplorer {
    pub(super) fn render_tab_strip(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let view = cx.entity();
        let panel_shown = self.ui.panel_shown(window.viewport_size().width);
        let tabs: Vec<Tab> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let state = tab.read(cx);
                let method = state.request.method;
                let dirty = state.request.dirty;
                let view = view.clone();

                Tab::new(state.request.display_name(cx))
                    .prefix(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(scaled(9.5))
                            .font_bold()
                            .text_color(method.color(cx))
                            .child(method.short()),
                    )
                    .when(dirty, |this| {
                        this.suffix(div().size(px(6.)).rounded_full().bg(cx.theme().primary))
                    })
                    .on_close(t(api_explorer::Text::CloseRequest, cx), move |_, cx| {
                        view.update(cx, |this, cx| this.close_tab(index, cx));
                    })
            })
            .collect();

        h_flex()
            .w_full()
            .min_w_0()
            .h(px(TAB_STRIP_HEIGHT))
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .bg(surface(cx))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("toggle-panel")
                    .ghost()
                    .xsmall()
                    .icon(AppIcon::PanelLeft)
                    .text_color(faint(cx))
                    .tooltip(t(api_collections::Text::TogglePanel, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.panel = Some(!panel_shown);
                        cx.notify();
                    })),
            )
            .child(
                underline_tabs(
                    "request-tabs",
                    tabs,
                    self.ui.active_tab,
                    move |index, _, cx| {
                        view.update(cx, |this, cx| {
                            this.ui.active_tab = index;
                            cx.notify();
                        });
                    },
                    cx,
                )
                .flex_initial(),
            )
            .child(
                Button::new("new-request-tab")
                    .ghost()
                    .xsmall()
                    .icon(AppIcon::Plus)
                    .text_color(faint(cx))
                    .tooltip(t(api_explorer::Text::NewRequest, cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_tab(window, cx);
                    })),
            )
            .into_any_element()
    }
}
