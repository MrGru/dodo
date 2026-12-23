//! The response status badge and the method mark.

use dodo_ui::{scaled, tag};
use gpui_kit::component::StyledExt as _;
use gpui_kit::{App, Div, Styled as _, px};

use crate::models::exchange::StatusClass;
use crate::models::method::HttpMethod;

/// The status number and the server's reason phrase (`200 OK`), in the colour
/// of its class. The reason is wire text, like a header value, and is drawn as
/// the server sent it; an empty one leaves the number alone.
pub fn status_tag(status: u16, reason: &str, class: StatusClass, cx: &App) -> Div {
    let text = format!("{status} {reason}");
    tag(text.trim_end().to_string(), Some(class.color(cx)), cx)
}

/// A method beside a request's name, one width for all of them so the names
/// after it line up.
pub fn method_pill(method: HttpMethod, cx: &App) -> Div {
    tag(method.short(), Some(method.color(cx)), cx)
        .w(px(38.))
        .px_0()
        .justify_center()
        .rounded(px(4.))
        .font_bold()
        .text_size(scaled(9.5))
}
