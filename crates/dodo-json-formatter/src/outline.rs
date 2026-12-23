//! Everything a tab knows about its document that does not need a window: the
//! live validity badge, the three rewrites (Format, Minify, Sort Keys) and the
//! Split Tree's items.
//!
//! The tree is gpui-component's `TreeState`, which is virtualized and has room
//! for one string per row. So a row's **id is its JSON Pointer** and its
//! **label is the value as drawn** (`"Dodo"`, `42`, `{3}`); the key is the
//! pointer's last segment and the colour follows from the label's first byte.
//! (An array element's segment is written `~[3`, which no escaped key can be,
//! so a row knows an index from the key `"3"` without its parent.)
//! Nothing is looked up beside the tree, so the two cannot disagree, and the
//! pointer stays the same across edits, which is what lets a collapsed branch
//! stay collapsed while the user types.

use std::collections::HashSet;

use gpui_kit::SharedString;
use gpui_kit::component::tree::TreeItem;
use serde::Serialize as _;
use serde_json::Value;

/// What the badge says about the editor's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Validity {
    Empty,
    Valid {
        bytes: usize,
    },
    /// 1-based, as serde_json reports them.
    Invalid {
        line: usize,
        column: usize,
    },
}

/// Parses `text` for the badge, handing back the value when it parsed.
pub(crate) fn check(text: &str) -> (Validity, Option<Value>) {
    if text.trim().is_empty() {
        return (Validity::Empty, None);
    }
    match serde_json::from_str::<Value>(text) {
        Ok(value) => (Validity::Valid { bytes: text.len() }, Some(value)),
        Err(err) => (
            Validity::Invalid {
                line: err.line(),
                column: err.column(),
            },
            None,
        ),
    }
}

/// The toolbar's three rewrites of a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rewrite {
    Format,
    Minify,
    /// Formats with every object's keys sorted, at every depth. Only
    /// meaningful because serde_json's `preserve_order` is on, which is why
    /// the crate's manifest asks for it rather than inheriting it.
    SortKeys,
}

pub(crate) fn rewrite(text: &str, rewrite: Rewrite, width: usize) -> serde_json::Result<String> {
    let mut value = serde_json::from_str::<Value>(text)?;
    Ok(match rewrite {
        Rewrite::Format => pretty_print(&value, width),
        Rewrite::Minify => value.to_string(),
        Rewrite::SortKeys => {
            value.sort_all_objects();
            pretty_print(&value, width)
        }
    })
}

fn pretty_print(value: &Value, width: usize) -> String {
    let indent = " ".repeat(width);
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent.as_bytes());
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    value
        .serialize(&mut ser)
        .expect("serializing serde_json::Value cannot fail");
    String::from_utf8(buf).expect("serde_json emits valid UTF-8")
}

/// "482 B", "4.7 KB", "1.2 MB". Units are the same in every language.
pub(crate) fn size(bytes: usize) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

/// A string longer than this is cut in its row; the editor still has all of
/// it. Shaping a megabyte of text for one row would cost a frame.
const MAX_LABEL_CHARS: usize = 160;

/// The tree's one root item for `value`, every branch expanded except those
/// whose pointer is in `collapsed`.
pub(crate) fn items(value: &Value, collapsed: &HashSet<SharedString>) -> Vec<TreeItem> {
    vec![item(String::new(), value, collapsed)]
}

fn item(pointer: String, value: &Value, collapsed: &HashSet<SharedString>) -> TreeItem {
    let children: Vec<TreeItem> = match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, child)| item(format!("{pointer}/{}", escape(key)), child, collapsed))
            .collect(),
        Value::Array(list) => list
            .iter()
            .enumerate()
            .map(|(ix, child)| item(format!("{pointer}/{INDEX_MARK}{ix}"), child, collapsed))
            .collect(),
        _ => Vec::new(),
    };
    let label = match value {
        Value::Object(map) => format!("{{{}}}", map.len()),
        Value::Array(list) => format!("[{}]", list.len()),
        Value::String(_) => {
            let quoted = value.to_string();
            match quoted.char_indices().nth(MAX_LABEL_CHARS) {
                Some((cut, _)) => format!("{}…", &quoted[..cut]),
                None => quoted,
            }
        }
        other => other.to_string(),
    };
    let id = SharedString::from(pointer);
    let expanded = !collapsed.contains(&id);
    let container = value.is_object() || value.is_array();
    TreeItem::new(id, label)
        .folder(container)
        .expanded(expanded)
        .children(children)
}

/// Opens an array element's segment. RFC 6901 leaves a `~` in a key followed
/// by `0` or `1` only.
const INDEX_MARK: &str = "~[";

/// RFC 6901: `~` and `/` inside a key.
fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// What a row is called, read back from the pointer's last segment.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Key {
    /// An object's key as the document spells it, quotes and escapes included.
    Name(String),
    /// An array element's position.
    Index(String),
}

/// `None` for the root.
pub(crate) fn key(pointer: &str) -> Option<Key> {
    let (_, last) = pointer.rsplit_once('/')?;
    Some(match last.strip_prefix(INDEX_MARK) {
        Some(ix) => Key::Index(ix.into()),
        None => Key::Name(Value::from(last.replace("~1", "/").replace("~0", "~")).to_string()),
    })
}

/// How many keys the document's objects have, at every depth.
pub(crate) fn count_keys(value: &Value) -> usize {
    match value {
        Value::Object(map) => map.len() + map.values().map(count_keys).sum::<usize>(),
        Value::Array(list) => list.iter().map(count_keys).sum(),
        _ => 0,
    }
}

/// How a row's value is coloured, read back from its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Container,
    String,
    Number,
    /// `true`, `false` and `null`.
    Literal,
}

pub(crate) fn kind(label: &str) -> Kind {
    match label.as_bytes().first() {
        Some(b'{' | b'[') => Kind::Container,
        Some(b'"') => Kind::String,
        Some(b't' | b'f' | b'n') => Kind::Literal,
        _ => Kind::Number,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_tells_empty_valid_and_invalid_apart() {
        assert_eq!(check("  \n").0, Validity::Empty);
        assert_eq!(check("[1]").0, Validity::Valid { bytes: 3 });
        assert_eq!(
            check("{\n  \"a\": }").0,
            Validity::Invalid { line: 2, column: 8 }
        );
    }

    #[test]
    fn format_keeps_key_order_and_sort_keys_sorts_every_level() {
        let text = r#"{"b":1,"a":{"z":[{"y":1,"x":2}]}}"#;
        assert_eq!(
            rewrite(text, Rewrite::Minify, 2).unwrap(),
            text,
            "preserve_order"
        );
        assert_eq!(
            rewrite(text, Rewrite::SortKeys, 1).unwrap(),
            "{\n \"a\": {\n  \"z\": [\n   {\n    \"x\": 2,\n    \"y\": 1\n   }\n  ]\n },\n \"b\": 1\n}"
        );
        assert!(rewrite("[1,", Rewrite::Format, 2).is_err());
    }

    #[test]
    fn rows_are_keyed_by_pointer_and_labelled_by_value() {
        let value: Value =
            serde_json::from_str(r#"{"a/b~c": [true, null], "s": "hi", "n": 1.5}"#).unwrap();
        let collapsed = HashSet::from([SharedString::from("/a~1b~0c")]);
        let root = &items(&value, &collapsed)[0];
        assert_eq!((root.id.as_ref(), root.label.as_ref()), ("", "{3}"));
        assert!(root.is_expanded());
        let list = &root.children[0];
        assert_eq!(list.id.as_ref(), "/a~1b~0c");
        assert!(!list.is_expanded());
        assert_eq!(key(&list.id), Some(Key::Name("\"a/b~c\"".into())));
        assert_eq!(key(&list.children[1].id), Some(Key::Index("1".into())));
        assert_eq!(key("/1"), Some(Key::Name("\"1\"".into())));
        assert_eq!(count_keys(&value), 3);
        assert_eq!(key(""), None);

        let labels: Vec<_> = root.children.iter().map(|i| i.label.to_string()).collect();
        assert_eq!(labels, ["[2]", "\"hi\"", "1.5"]);
        assert_eq!(
            labels.iter().map(|l| kind(l)).collect::<Vec<_>>(),
            [Kind::Container, Kind::String, Kind::Number]
        );
        assert_eq!(kind("null"), Kind::Literal);
        assert_eq!(kind("-3"), Kind::Number);
    }

    #[test]
    fn a_long_string_is_cut_in_its_row() {
        let value = Value::String("é".repeat(500));
        let label = &items(&value, &HashSet::new())[0].label;
        assert_eq!(label.chars().count(), MAX_LABEL_CHARS + 1);
        assert!(label.ends_with('…'));
    }

    #[test]
    fn sizes_read_in_bytes_kilobytes_and_megabytes() {
        assert_eq!(size(482), "482 B");
        assert_eq!(size(4800), "4.7 KB");
        assert_eq!(size(3 * 1_048_576), "3.0 MB");
    }
}
