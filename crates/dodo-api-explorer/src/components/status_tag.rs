//! The response status badge.

use gpui_kit::component::tag::Tag;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _};
use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _, div};

use crate::models::exchange::StatusClass;

/// The status number and the server's reason phrase (`200 OK`), in the colour
/// of its class. The reason is wire text, like a header value, and is drawn as
/// the server sent it; an empty one leaves the number alone.
///
/// `Tag::custom` takes background, foreground and border, so the class colour
/// is used at low opacity behind its own full-strength text — the same
/// treatment the app's error banner already uses for `danger`.
pub fn status_tag(status: u16, reason: &str, class: StatusClass, cx: &App) -> impl IntoElement {
    let color = class.color(cx);
    let text = format!("{status} {reason}");
    Tag::custom(color.opacity(0.15), color, color.opacity(0.4))
        .small()
        .rounded(cx.theme().radius)
        .child(
            div()
                .font_bold()
                .font_family(cx.theme().mono_font_family.clone())
                .child(text.trim_end().to_string()),
        )
}
