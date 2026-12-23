//! The dock's tab strip, drawn like the API Explorer's: 34px on the sidebar
//! surface, the active tab underlined, the `+` right after the last one.
//!
//! [`DockSkin`] has no setting for any of that, so this wraps it: every hook
//! but the strip and the padding under it is handed straight on. What the
//! dock's own strip does with a tab — select, drag to another slot, group or
//! edge, scroll the displayed one into view — is restated here over the same
//! `TabGroupContext` calls. The dock's zoom, collapse and close controls are
//! not, because a [`JsonTab`] switches all of them off.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use dodo_ui::{faint, scaled, surface};
use gpui_kit::base::ResizeHandleContext;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dock::{
    BasePanelView, DockArea, DockAreaRenderer, DockContext, DockPlacement, DockSkin, DragPanel,
    DropIndicator, NodeId, PanelHandle, PanelState, PanelStyle, TabGroupContext, TabGroupRenderer,
};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, IconName, Selectable as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::{json_formatter, t};
use crate::tab::JsonTab;

/// The API Explorer's strip height.
const HEIGHT: f32 = 34.;

/// Reported to the dock so its drop placeholder flies in from the right size.
const DRAG_PREVIEW: Size<Pixels> = size(px(96.), px(28.));

/// The formatter's dock, wearing this strip.
pub(crate) fn dock_area(window: &mut Window, cx: &mut App) -> Entity<DockArea> {
    let mut skin = None;
    let area = cx.new(|cx| {
        let inner = DockSkin::new(cx);
        skin = Some(inner.clone());
        DockArea::new("json-formatter", None, window, cx).with_renderer(Rc::new(Skin(inner)))
    });
    // Set once the area exists: the setters notify it.
    if let Some(skin) = skin {
        skin.set_panel_style(PanelStyle::TabBar, cx);
        skin.set_toggle_button_visible(false, cx);
    }
    area
}

struct Skin(Rc<DockSkin>);

impl DockAreaRenderer for Skin {
    fn frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.0.frame(window, cx)
    }

    fn split_frame(
        &self,
        node: NodeId,
        axis: Axis,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.0.split_frame(node, axis, window, cx)
    }

    fn center_frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.0.center_frame(window, cx)
    }

    fn render_split_handle(
        &self,
        handle: &ResizeHandleContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.0.render_split_handle(handle, window, cx)
    }

    fn closed_dock_extent(&self, placement: DockPlacement) -> Pixels {
        self.0.closed_dock_extent(placement)
    }

    fn render_dock(
        &self,
        dock: &DockContext,
        content: AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.0.render_dock(dock, content, window, cx)
    }

    fn build_placeholder(
        &self,
        state: &PanelState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<dyn BasePanelView>> {
        self.0.build_placeholder(state, window, cx)
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(Strip {
            inner: self.0.tab_group_renderer(),
            scroll: ScrollHandle::default(),
            displayed: Rc::new(Cell::new(None)),
        })
    }
}

/// One tab group's appearance. Built per group, so the scroll position is the
/// group's own.
struct Strip {
    inner: Rc<dyn TabGroupRenderer>,
    scroll: ScrollHandle,
    /// The tab the last frame displayed, so that a change scrolls to it.
    displayed: Rc<Cell<Option<usize>>>,
}

/// What follows the pointer while a tab is dragged.
struct DragPreview(SharedString);

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .w(DRAG_PREVIEW.width)
            .h(DRAG_PREVIEW.height)
            .px(px(10.))
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.secondary)
            .text_size(scaled(12.))
            .text_color(theme.foreground)
            .opacity(0.8)
            .child(self.0.clone())
    }
}

fn json_tab(panel: &Arc<dyn BasePanelView>) -> Option<Entity<JsonTab>> {
    panel.view().downcast::<JsonTab>().ok()
}

fn tab_title(panel: &Arc<dyn BasePanelView>, cx: &App) -> SharedString {
    match json_tab(panel) {
        Some(tab) => t(json_formatter::Text::TabTitle(tab.read(cx).number), cx),
        None => panel.panel_name(cx).into(),
    }
}

impl TabGroupRenderer for Strip {
    fn frame(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.inner.frame(group, window, cx)
    }

    /// Bare: the toolbar meets the strip's rule.
    fn content_frame(&self, _: &TabGroupContext, _: &mut Window, _: &mut App) -> Stateful<Div> {
        div().id("active-panel")
    }

    fn render_active_panel(
        &self,
        panel: AnyView,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.inner.render_active_panel(panel, group, window, cx)
    }

    fn render_drop_indicator(
        &self,
        indicator: DropIndicator,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.inner.render_drop_indicator(indicator, window, cx)
    }

    fn render_empty(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.inner.render_empty(group, window, cx)
    }

    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let active_ix = group.active_ix();
        if self.displayed.replace(Some(active_ix)) != Some(active_ix) {
            self.scroll.scroll_to_item(active_ix);
        }

        let tabs = (0..group.panels().len())
            .map(|ix| self.render_tab(group, ix, window, cx))
            .collect::<Vec<_>>();
        let active = group.active_panel();
        let new_tab = active
            .and_then(PanelHandle::of)
            .and_then(|panel| panel.toolbar_buttons(window, cx))
            .unwrap_or_default()
            .into_iter()
            .map(|button| button.xsmall().ghost().text_color(faint(cx)));

        TabBar::new("tab-bar")
            .underline()
            .xsmall()
            .track_scroll(&self.scroll)
            .h(px(HEIGHT))
            .px_3()
            .bg(surface(cx))
            .children(tabs)
            .last_empty_space(
                h_flex()
                    .self_stretch()
                    .flex_grow_1()
                    .flex_shrink_0()
                    .gap_1()
                    .children(new_tab)
                    .child(trailing_space(group)),
            )
            .suffix(
                h_flex()
                    .flex_shrink_0()
                    .occlude()
                    .children(self.render_menu(group, cx)),
            )
            .into_any_element()
    }
}

/// The rest of the strip, where a tab can be dropped to go last.
fn trailing_space(group: &TabGroupContext) -> impl IntoElement + use<> {
    div()
        .id("tab-bar-empty-space")
        .self_stretch()
        .flex_grow_1()
        .min_w_8()
        .when(group.is_droppable(), |this| {
            let group = group.clone();
            this.drag_over::<DragPanel>(|this, _, _, cx| this.bg(cx.theme().drop_target))
                .on_drop(move |drag: &DragPanel, window, cx| {
                    // Its own tab goes to the final slot, one from another
                    // group is appended.
                    let last = group.panels().len().saturating_sub(1);
                    let ix = (drag.source() == group.node()).then_some(last);
                    group.drop_panel(drag.clone(), ix, true, window, cx);
                })
        })
}

impl Strip {
    fn render_tab(
        &self,
        group: &TabGroupContext,
        ix: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> Tab {
        let panel = &group.panels()[ix];
        let label = tab_title(panel, cx);
        let title = PanelHandle::of(panel).map(|panel| panel.title(window, cx));
        // `drag_panel` answers for a group that may not be rearranged too.
        let drag = group
            .is_draggable()
            .then(|| group.drag_panel(ix, cx))
            .flatten();

        Tab::new()
            .aria_label(label.clone())
            .selected(ix == group.active_ix())
            // The library sets a height of its own after the caller's; this one
            // reaches the strip's rule, so the underline sits on it.
            .min_h(px(HEIGHT - 1.))
            .px_1()
            .children(title)
            .on_click({
                let (group, displayed) = (group.clone(), self.displayed.clone());
                move |_, window, cx| {
                    // The strip reveals a clicked tab itself.
                    displayed.set(Some(ix));
                    group.select_tab(ix, window, cx);
                }
            })
            .when_some(drag, |this, drag| {
                this.on_drag(drag, move |drag, offset, _, cx| {
                    cx.stop_propagation();
                    drag.set_drag_offset(offset);
                    drag.set_preview_size(DRAG_PREVIEW);
                    cx.new(|_| DragPreview(label.clone()))
                })
            })
            .when(group.is_droppable(), |this| {
                let group = group.clone();
                this.drag_over::<DragPanel>(|this, _, _, cx| {
                    this.border_l_2().border_color(cx.theme().drag_border)
                })
                .on_drop(move |drag: &DragPanel, window, cx| {
                    group.drop_panel(drag.clone(), Some(ix), true, window, cx);
                })
            })
    }

    /// The displayed tab's own menu, when it has anything in it.
    fn render_menu(&self, group: &TabGroupContext, cx: &App) -> Option<impl IntoElement + use<>> {
        let active = group.active_panel()?;
        if !json_tab(active)?.read(cx).offers_close(cx) {
            return None;
        }
        let panel = PanelHandle::of(active)?.panel();
        Some(
            Button::new("menu")
                .icon(IconName::Ellipsis)
                .xsmall()
                .ghost()
                .text_color(faint(cx))
                .tab_stop(false)
                .debug_selector(|| "dock-tab-bar-menu-button".into())
                .dropdown_menu(move |menu, window, cx| panel.dropdown_menu(menu, window, cx))
                .anchor(Anchor::TopRight),
        )
    }
}
