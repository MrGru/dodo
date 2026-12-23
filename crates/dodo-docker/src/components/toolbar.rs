//! The pre-styled row a page's controls sit in.
//!
//! Returns a bordered, padded [`gpui_kit::Div`] the caller fills with its search
//! bar, refresh button and (future) filter/create/bulk controls. Kept a bare
//! container rather than a builder so a page composes it with the flex helpers
//! it already uses, and so the Images/Volumes/Networks pages get the identical
//! frame for free.

use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::{Div, Styled as _, px};

/// A horizontal toolbar container: full width, on the sidebar surface, with a
/// bottom rule — the redesign's one toolbar row, whose left group (the page
/// switcher and any segment) and right group (search, actions, engine tag) are
/// pushed apart by `justify_between`.
///
/// It **wraps** (`flex_wrap`): on a wide window both groups sit on one row; when
/// the window is squeezed the right group flows onto a second row instead of
/// clipping off the right edge. The gap applies on both axes, so a wrapped row
/// keeps its vertical spacing.
pub fn toolbar(cx: &gpui_kit::App) -> Div {
    h_flex()
        .w_full()
        .flex_shrink_0()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2p5()
        .px(px(14.))
        .py_2p5()
        .bg(dodo_ui::surface(cx))
        .border_b_1()
        .border_color(cx.theme().border)
}
