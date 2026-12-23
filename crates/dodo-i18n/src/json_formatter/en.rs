//! The English column of the JSON formatter.

use std::borrow::Cow;

use super::Text;

pub(crate) fn text(text: Text) -> Cow<'static, str> {
    match text {
        Text::JsonPlaceholder => "Paste JSON here, then click Format.".into(),
        Text::IndentLabel => "Indent:".into(),
        Text::TabTitle(number) => format!("JSON {number}").into(),
        Text::NewTab => "New tab".into(),
        Text::CloseTab => "Close".into(),
        Text::CloseTabTitle(number) => format!("Close JSON {number}?").into(),
        Text::CloseTabMessage => "The text in this tab will be discarded.".into(),
        Text::Cancel => "Cancel".into(),
        Text::TooLargeToKeep => "This document was too large to keep when Dodo was closed.".into(),
        Text::IndentSpaces(count) => format!("{count} spaces").into(),
        Text::Minify => "Minify".into(),
        Text::SortKeys => "Sort Keys".into(),
        Text::Copy => "Copy".into(),
        Text::SplitTree => "Split Tree".into(),
        Text::RawOnly => "Raw Only".into(),
        Text::ValidBadge { size } => format!("✓ Valid JSON · {size}").into(),
        Text::InvalidBadge { line, column } => {
            format!("✕ Invalid · line {line}, col {column}").into()
        }
        Text::KeyCount(1) => "1 key".into(),
        Text::KeyCount(count) => format!("{count} keys").into(),
        Text::TreePlaceholder => "The tree appears once the JSON is valid.".into(),
        Text::InvalidJson {
            line,
            column,
            detail,
        } => format!("Invalid JSON at line {line}, column {column}: {detail}").into(),
    }
}
