//! Captured events are local to the source. macOS GPUI reports display-local
//! points, whereas Windows divides desktop pixels by each window's own DPI.
//! Cross the desktop in Quartz points or Windows device pixels respectively.

use gpui_kit::{
    App, Bounds, Pixels, PlatformDisplay, Point, Window, WindowBounds, WindowOptions, point,
};

use crate::layout::window_min_size;
use crate::session::{self, models::geometry};

#[derive(Clone, Copy)]
struct Space {
    offset: Point<Pixels>,
    scale: f32,
}

impl Space {
    fn desktop(self, position: Point<Pixels>) -> Point<Pixels> {
        self.offset + position * self.scale
    }

    fn local(self, position: Point<Pixels>) -> Point<Pixels> {
        (position - self.offset) / self.scale
    }
}

fn display_space(_display: &dyn PlatformDisplay) -> Space {
    let space = Space {
        offset: Point::default(),
        scale: 1.,
    };
    #[cfg(target_os = "macos")]
    let space = {
        use gpui_kit::px;
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGDisplayBounds(display: u32) -> objc2_foundation::NSRect;
        }
        // SAFETY: GPUI's MacDisplay id is a CGDirectDisplayID. This query
        // returns a CGRect (NSRect) by value and retains no pointers.
        let origin = unsafe { CGDisplayBounds(u64::from(_display.id()) as u32) }.origin;
        Space {
            offset: point(px(origin.x as f32), px(origin.y as f32)),
            ..space
        }
    };
    #[cfg(target_os = "windows")]
    let space = {
        let mut space = space;
        use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
        let (mut x, mut y) = (0, 0);
        // SAFETY: WindowsDisplay wraps HMONITOR in DisplayId. Both outputs
        // are valid until the call returns. Match GPUI's effective DPI.
        let monitor = u64::from(_display.id()) as _;
        if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) } == 0 && x > 0 {
            space.scale = x as f32 / 96.;
        }
        space
    };
    space
}

fn window_space(window: &Window, cx: &App) -> Space {
    let mut space = Space {
        offset: Point::default(),
        scale: 1.,
    };
    if cfg!(target_os = "macos")
        && let Some(display) = window.display(cx)
    {
        space = display_space(display.as_ref());
    } else if cfg!(target_os = "windows") {
        space.scale = window.scale_factor();
    }
    space.offset = space.desktop(window.bounds().origin);
    space
}

pub(super) fn desktop(position: Point<Pixels>, window: &Window, cx: &App) -> Point<Pixels> {
    window_space(window, cx).desktop(position)
}

pub(super) fn local(position: Point<Pixels>, window: &Window, cx: &App) -> Point<Pixels> {
    window_space(window, cx).local(position)
}

pub(super) fn place_at_drop(
    options: &mut WindowOptions,
    position: Point<Pixels>,
    window: &Window,
    cx: &App,
) {
    let position = desktop(position, window, cx);
    for display in cx.displays() {
        let local = display_space(display.as_ref()).local(position);
        if display.bounds().contains(&local) {
            let size = session::default_window_bounds(cx).get_bounds().size;
            let proposed = Bounds::new(
                local - point(size.width / 2., gpui_kit::component::TITLE_BAR_HEIGHT / 2.),
                size,
            );
            options.display_id = Some(display.id());
            options.window_bounds =
                geometry::place(proposed, &[display.visible_bounds()], window_min_size())
                    .map(WindowBounds::Windowed);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Space;
    use gpui_kit::{point, px};

    #[test]
    fn mac_display_origins_do_not_alias_on_a_second_screen() {
        let source = Space {
            offset: point(px(-1800.), px(-200.)),
            scale: 1.,
        };
        let target = Space {
            offset: point(px(100.), px(100.)),
            scale: 1.,
        };
        let at = source.desktop(point(px(1920.), px(360.)));
        assert_eq!(target.local(at), point(px(20.), px(60.)));
    }

    #[test]
    fn a_captured_drag_crosses_windows_at_different_dpi() {
        let source = Space {
            offset: point(px(2100.), px(300.)),
            scale: 1.5,
        };
        let target = Space {
            offset: point(px(250.), px(100.)),
            scale: 1.25,
        };
        let at = source.desktop(point(px(-1200.), px(0.)));
        assert_eq!(target.local(at), point(px(40.), px(160.)));
        assert_eq!(target.desktop(target.local(at)), at);
    }
}
