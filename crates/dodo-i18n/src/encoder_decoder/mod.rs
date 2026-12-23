//! The Encoder / Decoder tool, including the JWT parts.
//!
//! `en` and `vi` each render every variant below; the compiler names any
//! string a language has not been given.

pub(crate) mod en;
pub(crate) mod vi;

#[cfg(test)]
pub(crate) mod samples;

/// Which part of a JWT an error is about. Named per language like every
/// other string here — see `en::jwt_part` and `vi::jwt_part` — so a new
/// language has to say how it names the part, even if, as in Vietnamese, the
/// answer is to keep the English term of art.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JwtPart {
    Header,
    Payload,
}

/// How long until, or since, a JWT's `exp`: the largest whole unit only, the
/// badge being a glance rather than a countdown. Named per language — see
/// `en::span` and `vi::span`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Seconds(u64),
    Minutes(u64),
    Hours(u64),
    Days(u64),
}

/// The strings this area owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    // Encoder / decoder.
    FormatLabel,
    EncodeButton,
    DecodeButton,
    /// The input pane's title when encoding.
    PlainTextInput,
    /// The output pane's title when decoding.
    PlainTextOutput,
    /// "{format} Input" — the input pane's title when decoding. `format` is
    /// the mode's own name, already translated.
    FormatInput(String),
    /// "{format} Output (Live)" — the output pane's title when encoding.
    FormatOutput(String),
    UrlOutput,
    HexOutput,
    /// The JWT input pane's title.
    JwtInput,
    /// "HS256 · 3 segments" — `alg` is the header's own, kept verbatim.
    JwtSegments {
        alg: String,
    },
    /// The Header card's caption: what its fields say.
    JwtHeaderCaption,
    /// The Payload card's title, where the legend says just "Payload".
    JwtPayloadClaims,
    JwtHeaderLabel,
    JwtPayloadLabel,
    JwtSignatureLabel,
    EncoderInputPlaceholder,
    EncoderOutputPlaceholder,
    FormatBase64,
    FormatBase64UrlSafe,
    FormatUrl,
    FormatHex,
    FormatJwt,
    /// The live badge, by direction.
    LiveDecode,
    LiveEncode,
    CopyResult,
    JwtNotVerified,
    JwtValidFor(Span),
    JwtExpiredAgo(Span),

    // Encoder / decoder errors.
    JwtEncodeUnsupported,
    InvalidHexOddLength(usize),
    InvalidHexDigit {
        digit: char,
        position: usize,
    },
    /// base64's message is third-party English and is kept verbatim.
    InvalidBase64(String),
    InvalidPercentAt(usize),
    /// The UTF-8 error is third-party English and is kept verbatim.
    InvalidPercentEncoding(String),
    NotUtf8(String),
    JwtEmpty,
    JwtPartCount(usize),
    JwtPartNotBase64 {
        part: JwtPart,
        detail: String,
    },
    JwtPartNotJson {
        part: JwtPart,
        detail: String,
    },
    JwtPartNotRenderable {
        part: JwtPart,
        detail: String,
    },
}
