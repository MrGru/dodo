//! Quick navigation: the pasted-content routes and their editable patterns.
//!
//! `en` and `vi` each render every variant below; the compiler names any
//! string a language has not been given.

pub(crate) mod en;
pub(crate) mod vi;

#[cfg(test)]
pub(crate) mod samples;

/// The strings this area owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    CurlPattern,
    DatabasePattern,
    JwtPattern,
    JsonPattern,
    Base64Pattern,
    MermaidPattern,
    PatternInvalid(String),
    PatternTooLong {
        length: usize,
        limit: usize,
    },
    StoreError(String),
    StoreMissingVersion,
    StoreUnsupportedVersion {
        found: u64,
        understood: u32,
    },

    // The Spotlight: what a recognised paste is called, and the row that
    // opens it.
    KindCurl,
    KindDatabaseUri,
    KindJwt,
    KindJson,
    KindBase64,
    KindMermaid,
    /// `kind` and `tool` arrive already translated: one of the `Kind*` strings
    /// above and the receiving tool's sidebar title.
    OpenIn {
        kind: String,
        tool: String,
    },
    SpotlightNoMatch,
}
