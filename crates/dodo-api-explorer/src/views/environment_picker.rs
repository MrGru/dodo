//! The environment picker and the resolved-URL preview beside it.
//!
//! # The picker is in the request row; the preview is beneath it
//!
//! The redesign puts method, URL, environment and Send on one row, so the
//! picker sits there, between the URL bezel and the buttons. It used to have a
//! row of its own because a sixth control would squeeze the URL at a narrow
//! window; that is now handled by the bezel's minimum width and the picker
//! truncating its label first (see `request_bar`), so the URL keeps a usable
//! stretch and the picker gives way to its dot.
//!
//! The preview keeps a slim row of its own directly beneath, drawn only when
//! the URL holds a reference — it is about the URL directly above it, and it
//! is far too long to share a row with it.
//!
//! # The preview is the variable-aware affordance
//!
//! The brief asked for a way to see what a `{{token}}` currently resolves to,
//! ideally on hover or focus of the token itself. **That is not reachable with
//! this component set**: `InputState` renders its own rope through a custom
//! element and exposes no per-token hit region, no character-range hover and no
//! inline decoration API — only whole-field diagnostics, which are anchored to
//! parse positions rather than to hover. Building it would mean re-implementing
//! text layout outside the widget.
//!
//! What is here instead costs one row and answers the same question: whenever
//! the URL contains a reference, the row shows the URL **as it will be sent**,
//! with each unresolved name called out by name in the warning colour, and a
//! tooltip naming the scope each value came from. It appears only when there is
//! something to preview, so a request with no variables pays nothing.

use dodo_ui::{faint, scaled};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, StyledExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use crate::app_icon::AppIcon;
use crate::i18n::{api_variables, t};
use crate::models::interpolate::{has_reference, interpolate, resolve_all};
use crate::state::tab::RequestTabState;
use crate::views::environments_editor;
use crate::views::explorer::ApiExplorer;

/// How wide the picker trigger may grow before its label truncates. Fixed so
/// that a long environment name cannot take the URL's width.
const PICKER_MAX_W: gpui_kit::Pixels = px(180.);

impl ApiExplorer {
    /// The row under the request row: the resolved-URL preview, or nothing.
    pub(super) fn resolved_preview_row(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let preview = self.resolved_preview(tab, cx)?;
        Some(
            h_flex()
                .w_full()
                .min_w_0()
                .items_center()
                .px(px(14.))
                .py(px(5.))
                .border_b_1()
                .border_color(cx.theme().border)
                .child(preview)
                .into_any_element(),
        )
    }

    /// The picker itself: every environment, the "no environment" state, and
    /// the way into the editor.
    ///
    /// A `Popover` rather than a `Select` for the same reason the method picker
    /// is one: the list ends with an action ("Manage environments…") that is
    /// not a choice, and `Select` has nowhere to put it.
    pub(super) fn environment_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let environments = self.environments.environments().to_vec();
        let active = self.environments.active_id();
        let label = self
            .environments
            .active()
            .map(|environment| SharedString::from(environment.name.clone()))
            .unwrap_or_else(|| t(api_variables::Text::NoEnvironment, cx));

        let none_row = Button::new("environment-none")
            .ghost()
            .small()
            .w_full()
            .justify_start()
            .selected(active.is_none())
            .label(t(api_variables::Text::NoEnvironment, cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.environments.set_active(None);
                this.persist_environments(cx);
                this.environment_menu_open = false;
                cx.notify();
            }));

        let rows: Vec<gpui_kit::AnyElement> = environments
            .iter()
            .map(|environment| {
                let id = environment.id;
                Button::new(("environment-option", id as usize))
                    .ghost()
                    .small()
                    .w_full()
                    .justify_start()
                    .selected(active == Some(id))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .child(SharedString::from(environment.name.clone())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.environments.set_active(Some(id));
                        this.persist_environments(cx);
                        this.environment_menu_open = false;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();

        let empty = rows.is_empty();

        Popover::new("environment-picker")
            .open(self.environment_menu_open)
            .on_open_change(cx.listener(|this, open, _, cx| {
                this.environment_menu_open = *open;
                cx.notify();
            }))
            .trigger(
                // Sized to the request row: the bezel beside it is 34px.
                Button::new("environment-trigger")
                    .small()
                    .h(px(34.))
                    .px(px(10.))
                    .min_w_0()
                    .max_w(PICKER_MAX_W)
                    .bg(cx.theme().secondary)
                    .border_color(cx.theme().border)
                    .text_color(cx.theme().muted_foreground)
                    .tooltip(t(api_variables::Text::SelectEnvironment, cx))
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap(px(6.))
                            .text_size(scaled(11.5))
                            .font_medium()
                            .child(
                                // Filled while an environment is in force, a
                                // ring while none is.
                                div()
                                    .size(px(8.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(cx.theme().muted_foreground)
                                    .when(active.is_some(), |this| {
                                        this.bg(cx.theme().muted_foreground)
                                    }),
                            )
                            .child(div().min_w_0().truncate().child(label))
                            .child(
                                Icon::new(IconName::ChevronsUpDown)
                                    .size(px(12.))
                                    .flex_shrink_0(),
                            ),
                    ),
            )
            .p_1()
            .w(px(240.))
            .child(
                v_flex()
                    .w_full()
                    .gap_0p5()
                    .child(none_row)
                    // The hint replaces the list only when there is no list —
                    // an empty popover would leave "how do I make one?"
                    // unanswered.
                    .when(empty, |this| {
                        this.child(
                            div()
                                .px_2()
                                .py_1()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(t(api_variables::Text::NoEnvironmentsYetHint, cx)),
                        )
                    })
                    .children(rows)
                    .child(
                        div()
                            .w_full()
                            .pt_1()
                            .mt_1()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .child(
                                Button::new("environment-manage")
                                    .ghost()
                                    .small()
                                    .w_full()
                                    .justify_start()
                                    .icon(AppIcon::Sliders)
                                    .label(t(api_variables::Text::ManageEnvironments, cx))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.environment_menu_open = false;
                                        cx.notify();
                                        this.open_environments_editor(window, cx);
                                    })),
                            ),
                    ),
            )
    }

    /// Opens the editor on the environment currently active, or on the
    /// collection scope when there is none.
    ///
    /// The starting scope's name and variables are read **here** and handed
    /// over: this runs inside a click listener, so the page entity is leased
    /// and the editor cannot read it back during construction.
    pub(super) fn open_environments_editor(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let scope = self.environments.active_id();
        let name = self
            .environments
            .active()
            .map(|environment| environment.name.clone())
            .unwrap_or_default();
        let variables = self.environments.variables(scope).to_vec();
        environments_editor::open(cx.entity(), scope, name, variables, window, cx);
    }

    /// The "Resolves to …" line, drawn only when the URL holds a reference.
    fn resolved_preview(
        &self,
        tab: &Entity<RequestTabState>,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let url = tab.read(cx).request.url.read(cx).value().to_string();
        if !has_reference(&url) {
            return None;
        }

        let variables = self.environments.variable_set();
        let missing: Vec<String> = resolve_all(&url, &variables)
            .into_iter()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name)
            .collect();

        // The tooltip names where each resolved value came from, which is the
        // second half of "what does this token mean right now".
        let sources: Vec<SharedString> = resolve_all(&url, &variables)
            .into_iter()
            .filter_map(|(name, value)| {
                value.is_some().then(|| {
                    let scope = variables
                        .lookup(&name)
                        .map(|(scope, _)| t(scope.label(), cx).to_string())
                        .unwrap_or_default();
                    t(api_variables::Text::ResolvesFrom { name, scope }, cx)
                })
            })
            .collect();

        let (text, warn) = match missing.first() {
            // Named rather than counted: one name is enough to fix it, and it
            // is the same sentence the send-time failure uses.
            Some(name) => (
                t(
                    api_variables::Text::UnresolvedVariablePreview(name.clone()),
                    cx,
                ),
                true,
            ),
            None => (
                interpolate(&url, &variables)
                    .map(SharedString::from)
                    // A recursion failure has no sensible preview text; the
                    // send-time banner explains it properly.
                    .unwrap_or_else(|_| t(api_variables::Text::NoActiveVariables, cx)),
                false,
            ),
        };

        let colour = if warn {
            cx.theme().warning
        } else {
            cx.theme().muted_foreground
        };

        Some(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .text_size(scaled(11.))
                .text_color(colour)
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(faint(cx))
                        .child(t(api_variables::Text::ResolvedUrlLabel, cx)),
                )
                .child(
                    div()
                        .id("resolved-url-preview")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(cx.theme().mono_font_family.clone())
                        .child(text)
                        .when(!sources.is_empty(), |this| {
                            let sources = SharedString::from(
                                sources
                                    .iter()
                                    .map(SharedString::to_string)
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            );
                            // A plain element's `tooltip` takes a builder, not
                            // a string — only `Button` has the string-shaped
                            // convenience this file uses elsewhere.
                            this.tooltip(move |window, cx| {
                                Tooltip::new(sources.clone()).build(window, cx)
                            })
                        }),
                )
                .into_any_element(),
        )
    }
}
