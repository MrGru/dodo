//! The HTTP methods the request bar offers, and how each one is coloured.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Hsla};

/// The nine methods in the method dropdown, in the order they are listed.
///
/// Deliberately a closed enum rather than a free-text field: an HTTP method is
/// a token from a fixed set here, and keeping it closed is what lets
/// [`HttpMethod::color`] be exhaustive.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Options,
    Head,
    Connect,
    Trace,
}

impl HttpMethod {
    pub const ALL: [HttpMethod; 9] = [
        HttpMethod::Get,
        HttpMethod::Post,
        HttpMethod::Put,
        HttpMethod::Patch,
        HttpMethod::Delete,
        HttpMethod::Options,
        HttpMethod::Head,
        HttpMethod::Connect,
        HttpMethod::Trace,
    ];

    /// The wire spelling, which is also what is shown on screen.
    ///
    /// This is not localized and never will be: `GET` is a protocol token, not
    /// a word, and translating it would produce an invalid request.
    pub fn as_str(self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
            HttpMethod::Patch => "PATCH",
            HttpMethod::Delete => "DELETE",
            HttpMethod::Options => "OPTIONS",
            HttpMethod::Head => "HEAD",
            HttpMethod::Connect => "CONNECT",
            HttpMethod::Trace => "TRACE",
        }
    }

    /// The spelling where a method is a mark beside a name rather than a value:
    /// one narrow column has to hold every one of them.
    pub fn short(self) -> &'static str {
        match self {
            HttpMethod::Delete => "DEL",
            HttpMethod::Options => "OPT",
            HttpMethod::Connect => "CONN",
            _ => self.as_str(),
        }
    }

    /// The method a token names, case-insensitively, or `None` for one this
    /// build has no variant for.
    ///
    /// `None` rather than a default: every caller — a pasted cURL command, a
    /// Postman import, a script setting `pm.request.method` — has its own right
    /// answer for an unknown verb, and silently substituting `GET` is not one
    /// of them.
    pub fn parse(token: &str) -> Option<Self> {
        let token = token.trim();
        Self::ALL
            .into_iter()
            .find(|method| method.as_str().eq_ignore_ascii_case(token))
    }

    /// Whether a request body means anything for this method.
    ///
    /// `GET`, `HEAD`, `CONNECT` and `TRACE` have no defined semantics for one;
    /// servers, proxies and caches are entitled to drop it, and `TRACE` is
    /// forbidden from carrying one outright. So an edited body is left out of
    /// those requests rather than sent into a black hole — and the Body tab
    /// says so on screen instead of the request quietly differing from the
    /// editor. `DELETE` and `OPTIONS` keep theirs: both are used with a body in
    /// practice.
    pub fn carries_body(self) -> bool {
        !matches!(
            self,
            HttpMethod::Get | HttpMethod::Head | HttpMethod::Connect | HttpMethod::Trace
        )
    }

    /// The accent the method is drawn in, taken from the active theme rather
    /// than from fixed hex values, so the colour coding survives a theme
    /// change instead of clashing with it.
    ///
    /// The mapping follows the convention every HTTP client shares: read is
    /// green, create is the accent, update is amber, destroy is red, and the
    /// metadata methods stay quiet.
    pub fn color(self, cx: &App) -> Hsla {
        match self {
            HttpMethod::Get => cx.theme().success,
            HttpMethod::Post => cx.theme().primary,
            HttpMethod::Put | HttpMethod::Patch => cx.theme().warning,
            HttpMethod::Delete => cx.theme().danger,
            HttpMethod::Options | HttpMethod::Head | HttpMethod::Connect | HttpMethod::Trace => {
                cx.theme().muted_foreground
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HttpMethod;

    #[test]
    fn all_methods_are_listed_once() {
        let mut seen = Vec::new();
        for method in HttpMethod::ALL {
            assert!(
                !seen.contains(&method.as_str()),
                "{} appears twice in HttpMethod::ALL",
                method.as_str()
            );
            seen.push(method.as_str());
        }
        assert_eq!(seen.len(), 9);
    }

    #[test]
    fn the_methods_that_carry_a_body_are_the_writing_ones() {
        for method in HttpMethod::ALL {
            let expected = matches!(
                method,
                HttpMethod::Post
                    | HttpMethod::Put
                    | HttpMethod::Patch
                    | HttpMethod::Delete
                    | HttpMethod::Options
            );
            assert_eq!(
                method.carries_body(),
                expected,
                "{} carries a body when it should not, or the reverse",
                method.as_str()
            );
        }
    }

    #[test]
    fn wire_spelling_is_uppercase_ascii() {
        for method in HttpMethod::ALL {
            let name = method.as_str();
            assert!(
                name.chars().all(|c| c.is_ascii_uppercase()),
                "{name} is not a bare uppercase HTTP token"
            );
        }
    }
}
