//! The English column of quick navigation.

use std::borrow::Cow;

use super::Text;

pub(crate) fn text(text: Text) -> Cow<'static, str> {
    match text {
        Text::CurlPattern => "cURL pattern".into(),
        Text::DatabasePattern => "Database URI pattern".into(),
        Text::JwtPattern => "JWT pattern".into(),
        Text::JsonPattern => "JSON pattern".into(),
        Text::Base64Pattern => "Base64 pattern".into(),
        Text::MermaidPattern => "Mermaid pattern".into(),
        Text::PatternInvalid(detail) => {
            format!("This pattern is not valid, so the built-in one is being used: {detail}").into()
        }
        Text::PatternTooLong { length, limit } => format!(
            "This pattern is {length} characters long; the limit is {limit}. The built-in one \
                 is being used."
        )
        .into(),
        Text::StoreError(detail) => {
            format!("quick-nav.json could not be read or written: {detail}").into()
        }
        Text::StoreMissingVersion => {
            "quick-nav.json carries no version, so it was not written by dodo. It is being \
                 left alone and the defaults are in use."
                .into()
        }
        Text::StoreUnsupportedVersion { found, understood } => format!(
            "quick-nav.json is version {found}; this dodo understands {understood}. The \
                 defaults are in use and the file is being left alone."
        )
        .into(),
        Text::KindCurl => "cURL command".into(),
        Text::KindDatabaseUri => "Database URI".into(),
        Text::KindJwt => "JWT".into(),
        Text::KindJson => "JSON".into(),
        Text::KindBase64 => "Base64 text".into(),
        Text::KindMermaid => "Mermaid diagram".into(),
        Text::Recognises => "Recognises:".into(),
        Text::ClipboardDetected { kind } => format!("Clipboard detected: {kind}").into(),
        Text::QueryDetected { kind } => format!("Detected: {kind}").into(),
        Text::OpenIn { tool } => format!("Open in {tool}").into(),
        Text::HintMove => "Move".into(),
        Text::HintOpen => "Open".into(),
        Text::HintClose => "Close".into(),
        Text::AboutApiExplorer => "Send HTTP requests".into(),
        Text::AboutDocker => "Containers, images, volumes and networks".into(),
        Text::AboutDatabase => "Browse schemas and run queries".into(),
        Text::AboutDiagram => "Draw on an endless canvas".into(),
        Text::AboutMermaid => "Diagrams from text, with a live preview".into(),
        Text::AboutCleaner => "Find and remove what takes up space".into(),
        Text::AboutJsonFormatter => "Format & tree".into(),
        Text::AboutEncoderDecoder => "Inspect tokens; Base64, URL and hex".into(),
        Text::AboutInputMethod => "Vietnamese Telex & VNI typing".into(),
        Text::AboutSettings => "Theme, language and features".into(),
        Text::SpotlightNoMatch => {
            "No tool matches, and this is not a format dodo recognises.".into()
        }
    }
}
