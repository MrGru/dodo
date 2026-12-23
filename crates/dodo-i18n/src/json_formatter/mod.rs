//! The JSON formatter tool.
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
    // JSON formatter.
    JsonPlaceholder,
    IndentLabel,
    /// "JSON {number}" — a document tab's title.
    TabTitle(usize),
    /// Tooltip of the tab bar's `+` button.
    NewTab,
    /// Closes a tab: its X, its menu entry, and the confirmation's button.
    CloseTab,
    /// "Close JSON {number}?" — asked before closing a tab that has text.
    CloseTabTitle(usize),
    CloseTabMessage,
    Cancel,
    /// Shown in a restored tab whose text was over the size kept on disk.
    TooLargeToKeep,
    /// "{count} spaces" — the indent-width dropdown options.
    IndentSpaces(usize),
    /// Toolbar: compacts the document onto one line.
    Minify,
    /// Toolbar: formats with every object's keys sorted.
    SortKeys,
    /// Toolbar: copies the editor's text to the clipboard.
    Copy,
    /// The view switch: the editor beside a tree of the document.
    SplitTree,
    /// The view switch: the editor alone.
    RawOnly,
    /// "✓ Valid JSON · {size}" — the live badge. `size` is already "482 B".
    ValidBadge {
        size: String,
    },
    /// "✕ Invalid · line {line}, col {column}" — the live badge.
    InvalidBadge {
        line: usize,
        column: usize,
    },
    /// "{count} keys" — the document's size in the status bar.
    KeyCount(usize),
    /// The tree pane before the document has ever parsed.
    TreePlaceholder,
    /// serde_json's message is third-party English and is kept verbatim.
    InvalidJson {
        line: usize,
        column: usize,
        detail: String,
    },
}
