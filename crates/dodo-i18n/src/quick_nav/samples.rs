//! One sample per [`Text`] variant, for the language tests.
//!
//! `samples!` also emits an exhaustive `match` over [`Text`], so a variant
//! with no entry here is a compile error.

use crate::tests::{DETAIL, NUMBER, NUMBER_TEXT, Sample, plain, term, with};

use super::Text;

samples! {
    plain CurlPattern;
    plain DatabasePattern;
    plain JwtPattern;
    plain JsonPattern;
    plain Base64Pattern;
    plain MermaidPattern;
    with PatternInvalid(DETAIL.into()) [DETAIL];
    with PatternTooLong { length: NUMBER, limit: 512 } [NUMBER_TEXT, "512"];
    with StoreError(DETAIL.into()) [DETAIL];
    plain StoreMissingVersion;
    with StoreUnsupportedVersion { found: 9, understood: 1 } ["9", "1"];
    plain KindCurl;
    plain KindDatabaseUri;
    term KindJwt;
    term KindJson;
    plain KindBase64;
    plain KindMermaid;
    plain Recognises;
    with ClipboardDetected { kind: DETAIL.into() } [DETAIL];
    with QueryDetected { kind: DETAIL.into() } [DETAIL];
    with OpenIn { tool: "Toolname".into() } ["Toolname"];
    plain HintMove;
    plain HintOpen;
    plain HintClose;
    plain AboutApiExplorer;
    plain AboutDocker;
    plain AboutDatabase;
    plain AboutDiagram;
    plain AboutMermaid;
    plain AboutCleaner;
    plain AboutJsonFormatter;
    plain AboutEncoderDecoder;
    plain AboutInputMethod;
    plain AboutSettings;
    plain SpotlightNoMatch;
}
