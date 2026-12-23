use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::pages::{card, highlighted, scaled};
use super::search::Setting;
use crate::app_icon::AppIcon;
use crate::i18n::{Str, shell, t};
use crate::layout::Layout;
use crate::session::models::features::{FeatureError, Features};
use crate::tools::View;

/// Height of one row on the Features page.
///
/// Fixed so that the rows are a regular ladder however long a tool's name is,
/// which is what makes a drag land where it looks like it will. `h_8` is the
/// height a `SidebarMenuItem` row uses, so the list reads as the sidebar it
/// edits.
const FEATURE_ROW_HEIGHT: Pixels = px(34.);

/// The Features section: every tool under its block's name, in the sidebar's
/// own order.
///
/// The state it edits is `Layout`'s rather than a global's: the two side
/// effects that must follow every change — persisting the list, and moving the
/// pane off a tool that is no longer listed — belong to the pane.
/// [`Layout::set_tool_enabled`] and [`Layout::move_tool`] are the seam.
pub(super) fn section(layout: &WeakEntity<Layout>, highlight: Option<Setting>, cx: &App) -> Div {
    let Some(pane) = layout.upgrade() else {
        return div();
    };
    let features = pane.read(cx).features();
    let mut block = None;
    card(cx)
        .gap_1()
        .when(highlight == Some(Setting::Features), |this| {
            highlighted(this, cx)
        })
        .children(
            features
                .all()
                .iter()
                .enumerate()
                .filter_map(|(ix, feature)| {
                    let view = View::lookup(feature.code)?;
                    let starts_block = block.replace(view.group()) != Some(view.group());
                    Some(
                        v_flex()
                            .w_full()
                            .when(starts_block, |this| {
                                this.child(
                                    div()
                                        .px_1()
                                        .pb_1()
                                        .when(ix > 0, |this| this.pt_2())
                                        .text_size(scaled(10.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(cx.theme().sidebar_foreground)
                                        .child(t(view.group().title(), cx).to_uppercase()),
                                )
                            })
                            .child(feature_row(layout, view, ix, features, cx)),
                    )
                }),
        )
}

/// One tool's row: the handle, the tool, the two move buttons, the switch.
///
/// `locked` is "this is the last tool the sidebar has", which
/// `Features::can_toggle` answers — **not** `can_hide`, which is also false for
/// a tool that is already hidden and would draw every hidden tool's switch dead,
/// making switching one off a one-way door.
///
/// A locked switch is drawn **disabled with the reason beside it** rather than
/// left live to refuse a press: the refusal is the same either way —
/// [`Layout::set_tool_enabled`] enforces it whatever the control does — but a
/// control that visibly cannot be pressed, next to a sentence saying why,
/// explains itself before the user is puzzled rather than after.
fn feature_row(
    layout: &WeakEntity<Layout>,
    view: View,
    ix: usize,
    features: &Features,
    cx: &App,
) -> AnyElement {
    let code = view.code();
    let enabled = features.is_enabled(code);
    let locked = !features.can_toggle(code);
    let title = t(view.title(), cx);

    h_flex()
        .id(SharedString::from(format!("feature-row-{code}")))
        .w_full()
        .h(FEATURE_ROW_HEIGHT)
        .items_center()
        .gap_2()
        .px_1()
        .rounded(cx.theme().radius)
        .border_2()
        .border_color(cx.theme().transparent)
        // The drop half of the drag. `drag_over` draws the row the tool would
        // land on, so the gesture says where it is going before it is let go.
        // A row of another block takes no drop: a tool stays in its own.
        .can_drop(move |drag, _, _| {
            drag.downcast_ref::<DragTool>()
                .and_then(|drag| View::lookup(drag.code))
                .is_some_and(|dragged| dragged.group() == view.group())
        })
        .drag_over::<DragTool>(|this, _, _, cx| {
            this.border_color(cx.theme().drag_border)
                .bg(cx.theme().accent.opacity(0.4))
        })
        .on_drop({
            let layout = layout.clone();
            move |drag: &DragTool, _, cx| {
                let code = drag.code;
                _ = layout.update(cx, |pane, cx| pane.move_tool(code, ix, cx));
            }
        })
        .child({
            // The grab half. Only the handle starts a drag, so pressing the
            // switch or a move button never does.
            let hint = t(shell::Text::FeatureDragToReorder, cx);

            div()
                .id(SharedString::from(format!("feature-grip-{code}")))
                .flex_shrink_0()
                .cursor_grab()
                .text_color(cx.theme().muted_foreground)
                .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
                .on_drag(
                    DragTool {
                        code,
                        title: title.clone(),
                    },
                    |drag, _, _, cx| {
                        cx.stop_propagation();
                        cx.new(|_| drag.clone())
                    },
                )
                .child(AppIcon::GripVertical.view())
        })
        .child(
            div()
                .flex_shrink_0()
                .text_color(cx.theme().sidebar_foreground)
                .child(view.icon().view()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .whitespace_nowrap()
                .text_size(scaled(12.5))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .when(locked, |this| {
            this.child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(t(FeatureError::LastVisibleTool.message(), cx)),
            )
        })
        .child(move_button(
            layout,
            code,
            "up",
            AppIcon::ArrowUp,
            shell::Text::FeatureMoveUp.into(),
            -1,
            !features.can_move(code, -1),
            cx,
        ))
        .child(move_button(
            layout,
            code,
            "down",
            AppIcon::ArrowDown,
            shell::Text::FeatureMoveDown.into(),
            1,
            !features.can_move(code, 1),
            cx,
        ))
        .child(
            Switch::new(SharedString::from(format!("feature-switch-{code}")))
                .checked(enabled)
                .disabled(locked)
                .tooltip(if locked {
                    t(FeatureError::LastVisibleTool.message(), cx)
                } else {
                    t(shell::Text::FeatureShowInSidebar, cx)
                })
                .on_click({
                    let layout = layout.clone();
                    move |checked: &bool, _, cx| {
                        let checked = *checked;
                        _ = layout.update(cx, |pane, cx| {
                            // The refusal is already drawn by the row: the
                            // switch that could produce one is disabled, so a
                            // press cannot reach here.
                            let _ = pane.set_tool_enabled(code, checked, cx);
                        });
                    }
                }),
        )
        .into_any_element()
}

/// One of the two reorder buttons, which are also the whole keyboard path
/// through this page — a drag has no keyboard equivalent, and the sidebar it
/// edits is keyboard-navigable.
///
/// A disabled button is not a tab stop (`Button::render` only calls
/// `track_focus` when it is enabled), so Tab skips the Up of a block's first
/// row and the Down of its last rather than landing on a control that does
/// nothing.
#[allow(clippy::too_many_arguments)]
fn move_button(
    layout: &WeakEntity<Layout>,
    code: &'static str,
    direction: &'static str,
    icon: AppIcon,
    label: Str,
    delta: isize,
    at_the_end: bool,
    cx: &App,
) -> Button {
    let layout = layout.clone();

    Button::new(SharedString::from(format!("feature-{direction}-{code}")))
        .ghost()
        .xsmall()
        .icon(icon)
        .tooltip(t(label, cx))
        .disabled(at_the_end)
        .on_click(move |_, _, cx| {
            _ = layout.update(cx, |pane, cx| pane.move_tool_by(code, delta, cx));
        })
}

/// The tool under the pointer during a drag, and the card that follows it.
///
/// gpui's drag-and-drop wants an entity to render the thing being dragged;
/// this is it. The card is deliberately the row's own label rather than a copy
/// of the row: a floating switch that cannot be pressed reads as a bug.
#[derive(Clone)]
struct DragTool {
    code: &'static str,
    title: SharedString,
}

impl Render for DragTool {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .id("drag-tool")
            .gap_2()
            .px_2()
            .py_1()
            .items_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .children(View::lookup(self.code).map(|view| view.icon().view()))
            .child(self.title.clone())
    }
}
