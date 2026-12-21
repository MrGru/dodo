//! A coloured status tag: a caption in the colour of its state.
//!
//! Generic on purpose — it takes a label and a colour, not a container status —
//! so any page can badge anything (an image's in-use state, a volume's driver)
//! with the same shape. The redesign's tag: the colour at low opacity behind its
//! own full-strength text, small monospaced caption, no outline, a 5px corner.

use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _};
use gpui_kit::{App, Hsla, IntoElement, ParentElement as _, SharedString, Styled as _, div, px};

/// A tag reading `label` in `color`.
pub fn status_badge(label: SharedString, color: Hsla, cx: &App) -> impl IntoElement {
    Tag::custom(color.opacity(0.14), color, color.opacity(0.))
        .small()
        .rounded(px(5.))
        .child(
            div()
                .font_semibold()
                .text_size(px(10.5))
                .font_family(cx.theme().mono_font_family.clone())
                .child(label),
        )
}
