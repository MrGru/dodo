//! One sample per [`Text`] variant, for the language tests.
//!
//! `samples!` also emits an exhaustive `match` over [`Text`], so a variant
//! with no entry here is a compile error.

use crate::tests::{DETAIL, NUMBER, NUMBER_TEXT, Sample, plain, term, with};

use super::Text;

samples! {
    plain JsonPlaceholder;
    plain IndentLabel;
    term TabTitle(NUMBER);
    plain NewTab;
    plain CloseTab;
    with CloseTabTitle(NUMBER) [NUMBER_TEXT];
    plain CloseTabMessage;
    plain Cancel;
    plain TooLargeToKeep;
    with IndentSpaces(NUMBER) [NUMBER_TEXT];
    plain Minify;
    plain SortKeys;
    plain Copy;
    plain SplitTree;
    plain RawOnly;
    with ValidBadge { size: DETAIL.into() } [DETAIL];
    with InvalidBadge { line: NUMBER, column: 77 } [NUMBER_TEXT, "77"];
    with KeyCount(NUMBER) [NUMBER_TEXT];
    plain TreePlaceholder;
    with InvalidJson { line: NUMBER, column: 77, detail: DETAIL.into() } [NUMBER_TEXT, "77", DETAIL];
}
