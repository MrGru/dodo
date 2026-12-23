//! The rail and detached windows are two hosts for the same tool entities.
//! A detached tool keeps its Features entry. Closing its window removes only
//! the host override, so even several tools can come back in any close order.

mod coordinates;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme, Sizable as _, TitleBar, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Layout, SIDEBAR_ICON_SIZE, View};
use crate::app_icon::AppIcon;
use crate::i18n::{shell, t};
use crate::session::Session;

/// Keep the workspace alive when only tool windows (or the tray) remain.
/// A GPUI handle identifies a native window without retaining that window.
struct Workspace(Entity<Layout>);
impl Global for Workspace {}

impl Layout {
    pub(crate) fn mount(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let layout = if let Some(workspace) = cx.try_global::<Workspace>() {
            workspace.0.clone()
        } else {
            let layout = cx.new(|cx| Self::new(window, cx));
            let weak = layout.downgrade();
            cx.on_window_closed(move |cx, id| {
                let _ = weak.update(cx, |this, cx| this.closed(id, cx));
            })
            .detach();
            cx.set_global(Workspace(layout.clone()));
            layout
        };
        layout.update(cx, |this, cx| {
            this.main = Some(window.window_handle());
            window.focus(&this.focus, cx);
            observe_host(None, window, cx);
            this.sync_docker(cx);
        });
        layout
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn main_window(cx: &App) -> Option<(WeakEntity<Self>, AnyWindowHandle)> {
        let layout = &cx.try_global::<Workspace>()?.0;
        Some((layout.downgrade(), layout.read(cx).main?))
    }

    fn closed(&mut self, id: WindowId, cx: &mut Context<Self>) {
        self.drag = None;
        if self.main.is_some_and(|host| host.window_id() == id) {
            self.main = None;
            self.sync_docker(cx);
        } else if let Some(view) = self
            .detached
            .iter()
            .find_map(|(&view, host)| (host.window_id() == id).then_some(view))
        {
            self.detached.remove(&view);
            if self.features.is_enabled(view.code()) {
                self.activate(view, cx);
            } else {
                self.reconcile_selection(cx);
            }
        }
    }

    pub(super) fn sync_docker(&self, cx: &mut App) {
        let visible = self.detached.contains_key(&View::Docker)
            || (self.main.is_some() && self.active == Some(View::Docker));
        self.panes.docker.update(cx, |docker, cx| {
            if visible {
                docker.activate(cx);
            } else {
                docker.set_section_active(false, cx);
            }
        });
    }

    pub(super) fn reconcile_selection(&mut self, cx: &mut Context<Self>) {
        let selected = self
            .active
            .filter(|view| {
                self.features.is_enabled(view.code()) && !self.detached.contains_key(view)
            })
            .or_else(|| self.visible_tools().next());
        if let Some(view) = selected
            && self.active != selected
        {
            self.activate(view, cx);
        } else {
            self.active = selected;
            self.sync_docker(cx);
            cx.notify();
        }
    }

    fn detach(
        &mut self,
        view: View,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut options = crate::window_options(Some(view.code()), cx);
        if options.window_bounds.is_none() {
            coordinates::place_at_drop(&mut options, position, window, cx);
        }
        let layout = cx.entity();
        // Commit the transfer inside the builder. A failed native open leaves
        // both the selected pane and the rail untouched.
        gpui_kit::open_window(options, cx, move |window, cx| {
            layout.update(cx, |this, cx| {
                this.detached.insert(view, window.window_handle());
                this.reconcile_selection(cx);
            });
            cx.new(|cx| Detached::new(view, layout, window, cx))
        })
        .detach_and_log_err(cx);
    }

    /// One rail row: its button, plus what rides inside it so that the rail's
    /// scroll element keeps one child per tool (`rail_gap` indexes into it) —
    /// a `header` above the button (the hairline and block name where the group
    /// changes) and the active `marker` beside it.
    pub(super) fn draggable_row(
        &self,
        button: Button,
        view: View,
        index: usize,
        header: Option<impl IntoElement>,
        marker: Option<impl IntoElement>,
        cx: &Context<Self>,
    ) -> Div {
        // The line is drawn only on rows of the dragged tool's own block: over
        // the row the gap precedes, or under the block's last row.
        let gap = self
            .drag
            .filter(|drag| drag.view.group() == view.group())
            .and_then(|drag| drag.gap);
        let last_of_block = self
            .visible_tools()
            .nth(index + 1)
            .is_none_or(|next| next.group() != view.group());
        let above = gap == Some(index);
        let below = gap == Some(index + 1) && last_of_block;
        div()
            .relative()
            .w_full()
            .flex_shrink_0()
            .children(header)
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(draggable(button, view, cx.entity()))
                    .children(marker)
                    .when(above || below, |row| {
                        row.child(
                            div()
                                .absolute()
                                .w_full()
                                .h_0p5()
                                .bg(cx.theme().drag_border)
                                .when(above, |line| line.top_0())
                                .when(below, |line| line.bottom_0()),
                        )
                    }),
            )
    }
}

// Subscriptions belong to each new window. The input listener itself is an
// app global, started only by input_method::load before the first window.
fn observe_host<T: 'static>(tool: Option<&'static str>, window: &mut Window, cx: &mut Context<T>) {
    cx.observe_window_bounds(window, move |_, window, cx| save_bounds(tool, window, cx))
        .detach();
    // A window opened from the tray may have missed an OS appearance change.
    crate::settings::follow_system(window.appearance(), cx);
    cx.observe_window_appearance(window, |_, window, cx| {
        crate::settings::follow_system(window.appearance(), cx);
    })
    .detach();
    #[cfg(target_os = "macos")]
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            crate::input_method::InputMethod::reconcile_event_tap_after_activation(cx);
        }
    })
    .detach();
}

fn save_bounds(tool: Option<&'static str>, window: &Window, cx: &mut App) {
    let display = window
        .display(cx)
        .and_then(|display| display.uuid().ok())
        .map(|uuid| uuid.to_string());
    Session::set_window(tool, window.window_bounds(), display, cx);
}

struct Detached {
    view: View,
    layout: Entity<Layout>,
    focus: FocusHandle,
}

impl Detached {
    fn new(
        view: View,
        layout: Entity<Layout>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        window.set_window_title(&t(view.title(), cx));
        observe_host(Some(view.code()), window, cx);
        save_bounds(Some(view.code()), window, cx);
        Self {
            view,
            layout,
            focus,
        }
    }
}

impl Render for Detached {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = Button::new("detached-tool")
            .ghost()
            .icon(AppIcon::GripVertical)
            .label(t(self.view.title(), cx))
            .tooltip(t(shell::Text::ReturnTool, cx))
            .on_click(|_, window, _| window.remove_window());
        let tab = draggable(tab, self.view, self.layout.clone());
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .track_focus(&self.focus)
            .map(|root| drag_events(root, self.layout.clone()))
            .child(TitleBar::new().child(tab))
            .child(self.layout.read(cx).tool_pane(self.view))
    }
}

/// GPUI starts the drag after its movement threshold and suppresses the click.
/// The source window keeps the mouse capture across native window boundaries.
#[derive(Clone, Copy)]
pub(super) struct Drag {
    view: View,
    source: AnyWindowHandle,
    gap: Option<usize>,
}

struct Preview(View);

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(cx.theme().radius)
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .child(self.0.icon().view().with_size(px(SIDEBAR_ICON_SIZE)))
            .child(t(self.0.title(), cx))
    }
}

fn draggable(mut button: Button, view: View, layout: Entity<Layout>) -> Button {
    button
        .interactivity()
        .on_drag(view, move |_, _, window, cx| {
            layout.update(cx, |this, _| {
                this.drag = Some(Drag {
                    view,
                    source: window.window_handle(),
                    gap: None,
                });
            });
            let weak = layout.downgrade();
            cx.new(|cx| {
                // GPUI can cancel a drag without delivering mouse-up.
                cx.on_release(move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        if this.drag.take().is_some() {
                            cx.notify();
                        }
                    });
                })
                .detach();
                Preview(view)
            })
        });
    button
}

pub(super) fn drag_events(root: Div, layout: Entity<Layout>) -> Div {
    let release = {
        let layout = layout.clone();
        move |event: &MouseUpEvent, window: &mut Window, cx: &mut App| {
            if event.button == MouseButton::Left && layout.read(cx).drag.is_some() {
                layout.update(cx, |this, cx| this.release(event.position, window, cx));
            }
        }
    };
    root.on_drag_move::<View>(move |event, window, cx| {
        layout.update(cx, |this, cx| {
            let gap = this.rail_gap(event.event.position, window, cx);
            if let Some(drag) = &mut this.drag
                && drag.gap != gap
            {
                drag.gap = gap;
                cx.notify();
            }
        });
    })
    .capture_any_mouse_up(release.clone())
    .on_mouse_up_out(MouseButton::Left, release)
}

impl Layout {
    /// The gap under the pointer, held inside the dragged tool's own block.
    fn rail_gap(&self, position: Point<Pixels>, window: &Window, cx: &mut App) -> Option<usize> {
        let main = self.main?;
        let group = self.drag?.view.group();
        let local = if main == window.window_handle() {
            position
        } else {
            let point = coordinates::desktop(position, window, cx);
            main.update(cx, |_, target, cx| {
                if !target.is_visible()
                    || target.has_active_dialog(cx)
                    || target.has_active_sheet(cx)
                {
                    return None;
                }
                Some(coordinates::local(point, target, cx))
            })
            .ok()??
        };
        if !self.rail_bounds.bounds().contains(&local) {
            return None;
        }
        // Actual GPUI child bounds account for rem size and native scaling.
        let index = self
            .visible_tools()
            .enumerate()
            .take_while(|(index, _)| {
                self.rail_bounds
                    .bounds_for_item(*index)
                    .is_some_and(|row| local.y >= row.center().y)
            })
            .count();
        let first = self
            .visible_tools()
            .filter(|view| view.group() < group)
            .count();
        let end = self
            .visible_tools()
            .filter(|view| view.group() <= group)
            .count();
        Some(index.clamp(first, end))
    }

    fn release(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let gap = self.rail_gap(position, window, cx);
        let Some(drag) = self.drag.take() else {
            return;
        };
        cx.notify();
        if drag.source != window.window_handle() || !cx.has_active_drag() {
            return;
        }
        if let Some(index) = gap {
            let next = self.visible_tools().nth(index).map(View::code);
            let in_place = self
                .visible_tools()
                .position(|view| view == drag.view)
                .is_some_and(|from| index == from || index == from + 1);
            if !in_place && self.features.move_before(drag.view.code(), next) {
                self.tool_list_changed(cx);
            }
            if self.detached.contains_key(&drag.view) {
                window.remove_window();
            }
        } else if self.main == Some(drag.source)
            && !Bounds::new(Point::default(), window.viewport_size()).contains(&position)
        {
            self.detach(drag.view, position, window, cx);
        }
    }
}
