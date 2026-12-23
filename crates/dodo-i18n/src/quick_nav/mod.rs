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
    /// Before the kinds above, listed as what the Spotlight recognises.
    Recognises,
    /// `kind` and `tool` arrive already translated: one of the `Kind*` strings
    /// above and the receiving tool's sidebar title. The first names what the
    /// clipboard held, the second what was typed or pasted into the box.
    ClipboardDetected {
        kind: String,
    },
    QueryDetected {
        kind: String,
    },
    OpenIn {
        tool: String,
    },
    /// What the keys drawn before each of these do.
    HintMove,
    HintOpen,
    HintClose,
    /// What each tool is for, after its name.
    AboutApiExplorer,
    AboutDocker,
    AboutDatabase,
    AboutDiagram,
    AboutMermaid,
    AboutCleaner,
    AboutJsonFormatter,
    AboutEncoderDecoder,
    AboutInputMethod,
    AboutSettings,
    SpotlightNoMatch,
}
