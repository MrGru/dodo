//! Layout state: panel sizes, collapse flags, and which tab is in front.
//!
//! Kept apart from the request and response state so that resizing a panel
//! cannot invalidate a response, and so that the split geometry is owned in one
//! place rather than being read off whatever view happens to render it.

use gpui_kit::component::resizable::ResizableState;
use gpui_kit::{AppContext as _, Context, Entity, Pixels, px};

/// Default width of the Collections panel. It is resizable and collapsible.
pub const COLLECTIONS_WIDTH: Pixels = px(224.);

/// Default height of the response viewer below the request editor.
///
/// The *response* pane is the sized one and the request pane is the one that
/// grows to fill the rest — deliberately, because the request is what is being
/// edited before any response exists, so it should get the larger share of a
/// short window rather than a fixed stub. A response arriving later does not
/// change either panel's geometry (the split is content-independent), so the
/// proportions never get yanked out from under a drag.
pub const RESPONSE_HEIGHT: Pixels = px(200.);

/// Smallest the request editor is allowed to shrink to when the response pane
/// is dragged up over it.
pub const REQUEST_MIN_HEIGHT: Pixels = px(160.);

/// Narrowest a request or response column may be dragged to while the two sit
/// side by side.
pub const COLUMN_MIN_WIDTH: Pixels = px(280.);

/// How much width the split needs before request and response sit side by side
/// rather than stacked: two columns of a usable width each.
const SIDE_BY_SIDE_MIN_WIDTH: f32 = 680.;

/// What the window spends left of this tool: dodo's rail, expanded (188 in
/// `src/layout.rs`). An estimate on the generous side, so a borderline window
/// stacks rather than squeezing two columns.
const RAIL_WIDTH: f32 = 188.;

/// The narrowest window that opens with the left panel showing. Below it the
/// panel would leave the request row less than its method, URL, environment and
/// Send need.
const PANEL_MIN_VIEWPORT: Pixels = px(760.);

/// Whether request and response sit side by side (the redesign's layout) or
/// stacked (the layout a narrow window still has room for).
///
/// Decided from the window, not from the split's measured bounds: a measured
/// width is last frame's, and reading it here would leave the layout one
/// resize behind with no event to catch it up.
pub fn side_by_side(viewport_width: Pixels, panel_shown: bool) -> bool {
    let panel = if panel_shown {
        f32::from(COLLECTIONS_WIDTH)
    } else {
        0.
    };
    f32::from(viewport_width) - RAIL_WIDTH - panel >= SIDE_BY_SIDE_MIN_WIDTH
}

/// Which view the left panel is showing: the Collections tree or the request
/// History. Each one's header holds the button to the other.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum LeftPanel {
    #[default]
    Collections,
    History,
}

pub struct UiState {
    /// left panel | (request and response). Held as an entity so the library's
    /// drag handling writes back into it, which is what makes a dragged size
    /// persist for the session.
    pub outer_split: Entity<ResizableState>,
    /// Request editor over response viewer, in a narrow window.
    pub inner_split: Entity<ResizableState>,
    /// Request editor beside response viewer. Its own state rather than
    /// `inner_split`'s, so a dragged height is never read back as a width.
    pub columns_split: Entity<ResizableState>,
    /// Which view the left panel shows.
    pub left_panel: LeftPanel,
    /// Whether the user wants the left panel, once the button at the start of
    /// the request tab strip has said so. Until then see
    /// [`UiState::panel_shown`].
    pub panel: Option<bool>,
    /// Index into the open tabs. Kept valid by [`UiState::clamp_active`].
    pub active_tab: usize,
}

impl UiState {
    pub fn new<T: 'static>(cx: &mut Context<T>) -> Self {
        Self {
            outer_split: cx.new(|_| ResizableState::default()),
            inner_split: cx.new(|_| ResizableState::default()),
            columns_split: cx.new(|_| ResizableState::default()),
            left_panel: LeftPanel::default(),
            panel: None,
            active_tab: 0,
        }
    }

    /// Whether the left panel is on screen: as the user last asked, or, with
    /// nothing asked, wherever it leaves the request row room to be used.
    pub fn panel_shown(&self, viewport_width: Pixels) -> bool {
        panel_shown(self.panel, viewport_width)
    }

    /// Keeps the active index inside the open tabs after one is closed.
    ///
    /// Closing the tab in front selects the one that took its place, or the new
    /// last tab if it was the final one — the behaviour every tabbed editor
    /// has, and the reason this is not just a `min`.
    pub fn clamp_active(&mut self, tab_count: usize) {
        if tab_count == 0 {
            self.active_tab = 0;
        } else if self.active_tab >= tab_count {
            self.active_tab = tab_count - 1;
        }
    }
}

fn panel_shown(asked: Option<bool>, viewport_width: Pixels) -> bool {
    asked.unwrap_or(viewport_width >= PANEL_MIN_VIEWPORT)
}

#[cfg(test)]
mod tests {
    use super::{panel_shown, side_by_side};
    use gpui_kit::px;

    #[test]
    fn a_wide_window_puts_request_and_response_side_by_side() {
        assert!(side_by_side(px(1280.), true));
        assert!(side_by_side(px(1000.), false));
    }

    #[test]
    fn a_narrow_window_stacks_them() {
        assert!(!side_by_side(px(900.), true));
        assert!(!side_by_side(px(720.), false));
    }

    #[test]
    fn collapsing_the_panel_can_buy_the_second_column() {
        assert!(!side_by_side(px(1000.), true));
        assert!(side_by_side(px(1000.), false));
    }

    #[test]
    fn the_panel_gives_way_in_a_narrow_window_unless_asked_for() {
        assert!(panel_shown(None, px(900.)));
        assert!(!panel_shown(None, px(604.)));
        assert!(panel_shown(Some(true), px(604.)));
        assert!(!panel_shown(Some(false), px(900.)));
    }

    /// `UiState` itself needs a `Context` to build, so the index arithmetic is
    /// tested through the same logic in a free function rather than not at all.
    fn clamp(active: usize, tab_count: usize) -> usize {
        if tab_count == 0 {
            0
        } else if active >= tab_count {
            tab_count - 1
        } else {
            active
        }
    }

    #[test]
    fn closing_a_middle_tab_keeps_the_index() {
        assert_eq!(clamp(1, 3), 1);
    }

    #[test]
    fn closing_the_last_tab_steps_back() {
        assert_eq!(clamp(2, 2), 1);
    }

    #[test]
    fn closing_the_only_tab_lands_on_zero() {
        assert_eq!(clamp(0, 0), 0);
    }
}
