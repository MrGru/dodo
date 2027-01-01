//! Reading the files — or the whole folder — a user picked into [`Node`]s the
//! tree can merge.
//!
//! | Source | Recognized by | Module |
//! |---|---|---|
//! | dodo's own saved format | a JSON array of nodes | here |
//! | Postman v2 collection | an object with an `item` array | [`postman`] |
//! | Postman environment / globals | a `values` array of keyed rows | `environment_import` |
//! | Apidog / Apifox project | an `apiCollection` array | [`apidog`] |
//! | OpenAPI 3 / Swagger 2 | an `openapi` or `swagger` key | [`openapi`] |
//! | Insomnia v4 / v5 export | its `_type` / `type` marker | [`insomnia`] |
//! | Bruno collection | a *folder* holding `bruno.json` | [`bruno`] |
//!
//! Every document but Bruno's may be JSON or YAML. Anything else is a reported
//! error rather than a guess. Ids on the returned nodes are placeholders —
//! [`CollectionTree::import`] re-numbers them so they cannot collide with the
//! tree they are merged into.
//!
//! # Everything that arrives in a file is somebody else's
//!
//! Every imported request is marked [`ScriptOrigin::Imported`], which is what
//! puts its scripts behind the consent gate. For the same reason a *file path*
//! in a foreign collection is never kept: a form row reading
//! `~/.ssh/id_rsa` would upload that file to whatever URL sits beside it the
//! first time the user pressed Send. The row survives with no file chosen,
//! which the Body tab marks as incomplete.
//!
//! dodo's own format is exempt from both: it is the user's own backup, and it
//! keeps whatever origin it was saved with.
//!
//! # What a folder import does with the files it does not want
//!
//! A folder of collections also holds `package.json`. An unrecognized file is
//! therefore not an error there; it is named in the [`ImportReport`] so that a
//! collection which *should* have been read does not vanish silently.
//!
//! [`CollectionTree::import`]: crate::models::collection::CollectionTree::import

mod apidog;
mod bruno;
mod insomnia;
mod openapi;
mod postman;

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::i18n::{Str, api_collections};
use crate::models::auth::AuthDraft;
use crate::models::body::{BodyDraft, BodyType};
use crate::models::collection::{Node, NodeKind};
use crate::models::key_value::{FieldKind, KeyValue};
use crate::models::script::ScriptOrigin;
use crate::models::snapshot::RequestSnapshot;
use crate::models::variables::{Environment, Variable};
use crate::services::environment_import::parse_environment_import;

/// The largest file an import reads. Far past any real collection; it exists so
/// that a database dump named `.json` in the picked folder is not parsed.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// How many directory entries a folder import looks at before refusing, so that
/// picking a home directory by mistake ends in a message rather than a crawl.
const MAX_ENTRIES: usize = 20_000;

/// How deep a folder import descends.
const MAX_DEPTH: usize = 16;

/// Past this many requests an import arrives folded up. The tree draws every
/// visible row each frame, so a few thousand open ones would be felt.
const MAX_EXPANDED_REQUESTS: usize = 50;

/// Why an import could not be read.
#[derive(Debug)]
pub enum ImportError {
    /// A file could not be read or understood.
    Unreadable { detail: String },
    /// A folder with nothing in it this module recognizes.
    NothingFound,
    /// A folder with more in it than [`MAX_ENTRIES`].
    FolderTooLarge,
}

impl ImportError {
    fn new(detail: impl Into<String>) -> Self {
        Self::Unreadable {
            detail: detail.into(),
        }
    }

    pub fn message(&self) -> Str {
        match self {
            Self::Unreadable { detail } => {
                api_collections::Text::CollectionImportError(detail.clone()).into()
            }
            Self::NothingFound => api_collections::Text::ImportNothingFound.into(),
            Self::FolderTooLarge => {
                api_collections::Text::ImportFolderTooLarge(MAX_ENTRIES as u64).into()
            }
        }
    }
}

/// Everything one import contributes.
///
/// A struct rather than a bare `Vec<Node>` because most formats carry the
/// variables their requests refer to; without them every `{{baseUrl}}` in the
/// tree just imported would fail to resolve.
#[derive(Debug, Default)]
pub struct Import {
    pub roots: Vec<Node>,
    /// Variables for the collection scope, which is always active.
    pub variables: Vec<Variable>,
    /// Environments the user can switch between.
    pub environments: Vec<Environment>,
}

/// What [`import_paths`] read, and what it has to say about it.
#[derive(Debug, Default)]
pub struct ImportReport {
    pub import: Import,
    requests: usize,
    files: usize,
    /// Names of the files that held nothing recognizable.
    skipped: Vec<String>,
    /// Variables two files gave different values. dodo has one collection
    /// scope, so only the first can be kept.
    conflicts: Vec<String>,
}

impl ImportReport {
    /// The lines the Collections panel shows once the import has landed.
    pub fn notices(&self) -> Vec<Str> {
        let mut lines = vec![
            api_collections::Text::ImportSummary {
                requests: self.requests as u64,
                files: self.files as u64,
            }
            .into(),
        ];
        if !self.import.environments.is_empty() {
            let count = self.import.environments.len() as u64;
            lines.push(api_collections::Text::ImportedEnvironments(count).into());
        }
        if !self.conflicts.is_empty() {
            lines.push(api_collections::Text::ImportConflicts(shortlist(&self.conflicts)).into());
        }
        if !self.skipped.is_empty() {
            lines.push(api_collections::Text::ImportSkipped(shortlist(&self.skipped)).into());
        }
        lines
    }

    fn add(&mut self, name: String, parsed: Result<Import, ImportError>) -> Option<ImportError> {
        let parsed = match parsed {
            Ok(parsed) if !parsed.roots.is_empty() || !parsed.environments.is_empty() => parsed,
            Ok(_) => {
                self.skipped.push(name);
                return None;
            }
            Err(error) => {
                self.skipped.push(name);
                return Some(error);
            }
        };

        self.files += 1;
        self.requests += parsed.roots.iter().map(count_requests).sum::<usize>();
        self.import.roots.extend(parsed.roots);
        self.import.environments.extend(parsed.environments);
        for variable in parsed.variables {
            match self
                .import
                .variables
                .iter()
                .find(|held| held.key == variable.key)
            {
                None => self.import.variables.push(variable),
                Some(held)
                    if held.value != variable.value && !self.conflicts.contains(&variable.key) =>
                {
                    self.conflicts.push(variable.key);
                }
                Some(_) => {}
            }
        }
        None
    }
}

/// The first few names, with a count standing in for the rest.
fn shortlist(names: &[String]) -> String {
    const SHOWN: usize = 3;
    let mut text = names[..names.len().min(SHOWN)].join(", ");
    if names.len() > SHOWN {
        text.push_str(&format!(" (+{})", names.len() - SHOWN));
    }
    text
}

/// Reads every picked path — files, folders or both — into one report.
///
/// Blocking: it walks directories and parses what it finds, so it belongs on
/// the background executor.
pub fn import_paths(paths: &[PathBuf]) -> Result<ImportReport, ImportError> {
    let mut report = ImportReport::default();
    let mut first_error = None;

    for path in paths {
        if path.is_dir() {
            let mut budget = MAX_ENTRIES;
            import_folder(path, 0, &mut budget, &mut report)?;
        } else if let Some(error) = report.add(file_name(path), import_file(path)) {
            first_error.get_or_insert(error);
        }
    }

    if report.files == 0 {
        return Err(first_error.unwrap_or(ImportError::NothingFound));
    }
    if report.requests > MAX_EXPANDED_REQUESTS {
        report.import.roots.iter_mut().for_each(fold);
    }
    Ok(report)
}

fn import_folder(
    dir: &Path,
    depth: usize,
    budget: &mut usize,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    // A Bruno collection *is* a folder: one file per request, and no single
    // file in it means anything alone.
    if dir.join(bruno::MANIFEST).is_file() {
        report.add(file_name(dir), bruno::import(dir, budget));
        return Ok(());
    }

    let entries = match list_folder(dir, budget) {
        Ok(entries) => entries,
        // The picked folder being unreadable is the whole answer; one
        // subfolder being unreadable is a line in the report.
        Err(error @ ImportError::Unreadable { .. }) if depth > 0 => {
            report.add(file_name(dir), Err(error));
            return Ok(());
        }
        Err(error) => return Err(error),
    };

    for entry in entries {
        if entry.is_dir {
            if depth < MAX_DEPTH {
                import_folder(&entry.path, depth + 1, budget, report)?;
            } else {
                report.skipped.push(file_name(&entry.path));
            }
        } else if has_extension(&entry.path, &["json", "yaml", "yml"]) {
            report.add(file_name(&entry.path), import_file(&entry.path));
        }
    }
    Ok(())
}

struct Entry {
    path: PathBuf,
    is_dir: bool,
}

/// A folder's files and subfolders in name order.
///
/// Hidden entries and `node_modules` are left out, and so are symbolic links:
/// following one is how a walk ends up in a loop, or outside what was picked.
fn list_folder(dir: &Path, budget: &mut usize) -> Result<Vec<Entry>, ImportError> {
    let unreadable = |err: std::io::Error| ImportError::new(format!("{}: {err}", dir.display()));
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(unreadable)? {
        *budget = budget.checked_sub(1).ok_or(ImportError::FolderTooLarge)?;
        let entry = entry.map_err(unreadable)?;
        let kind = entry.file_type().map_err(unreadable)?;
        let name = entry.file_name();
        let hidden = name.to_string_lossy().starts_with('.');
        if hidden || name == "node_modules" || !(kind.is_dir() || kind.is_file()) {
            continue;
        }
        entries.push(Entry {
            path: entry.path(),
            is_dir: kind.is_dir(),
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

fn import_file(path: &Path) -> Result<Import, ImportError> {
    let size = std::fs::metadata(path)
        .map_err(|err| ImportError::new(err.to_string()))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(ImportError::new(format!(
            "{} is larger than {} MB",
            file_name(path),
            MAX_FILE_BYTES / 1024 / 1024
        )));
    }
    parse_import(&std::fs::read(path).map_err(|err| ImportError::new(err.to_string()))?)
}

/// Parses one document into collections ready to merge into the tree.
pub fn parse_import(bytes: &[u8]) -> Result<Import, ImportError> {
    let value = parse_document(bytes)?;
    if value.is_array() {
        return serde_json::from_value::<Vec<Node>>(value)
            .map(|roots| Import {
                roots,
                ..Import::default()
            })
            .map_err(|err| ImportError::new(err.to_string()));
    }

    let is_list = |key: &str| value.get(key).is_some_and(Value::is_array);
    if is_list("item") {
        Ok(postman::import(&value))
    } else if is_list("apiCollection") {
        Ok(apidog::import(&value))
    } else if value.get("openapi").is_some() || value.get("swagger").is_some() {
        Ok(openapi::import(&value))
    } else if insomnia::recognizes(&value) {
        Ok(insomnia::import(value))
    } else if list(&value, "values")
        .first()
        .is_some_and(|row| row.get("key").is_some())
    {
        parse_environment_import(value.to_string().as_bytes())
            .map(|environments| Import {
                environments,
                ..Import::default()
            })
            .map_err(|_| ImportError::new(UNRECOGNIZED))
    } else {
        Err(ImportError::new(UNRECOGNIZED))
    }
}

const UNRECOGNIZED: &str = "unrecognized collection format";

/// JSON, or YAML when the text does not open like JSON — so a broken `.json`
/// reports JSON's own line and column rather than YAML's opinion of it.
fn parse_document(bytes: &[u8]) -> Result<Value, ImportError> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match bytes.trim_ascii_start().first() {
        Some(b'{' | b'[') => {
            serde_json::from_slice(bytes).map_err(|err| ImportError::new(err.to_string()))
        }
        _ => yaml_serde::from_slice(bytes).map_err(|err| ImportError::new(err.to_string())),
    }
}

// ---- What the format modules share -----------------------------------------

/// What a folder or collection hands down to the requests inside it. dodo has
/// no inheritance, so it is resolved here, once, into each request.
#[derive(Clone, Default)]
struct Inherited {
    auth: AuthDraft,
    headers: Vec<KeyValue>,
}

impl Inherited {
    /// A request's own headers followed by the inherited ones it does not
    /// override.
    fn headers_under(&self, mut own: Vec<KeyValue>) -> Vec<KeyValue> {
        for header in &self.headers {
            if !own
                .iter()
                .any(|held| held.enabled && held.key.eq_ignore_ascii_case(&header.key))
            {
                own.push(header.clone());
            }
        }
        own
    }
}

fn container(kind: NodeKind, name: impl Into<String>, children: Vec<Node>) -> Node {
    Node {
        id: 0,
        name: name.into(),
        kind,
        children,
        expanded: true,
    }
}

/// A request node. The one place a snapshot becomes a node, so that none can
/// miss being marked as somebody else's code.
fn request(name: impl Into<String>, mut snapshot: RequestSnapshot) -> Node {
    snapshot.script_origin = ScriptOrigin::Imported;
    container(NodeKind::Request(Box::new(snapshot)), name, Vec::new())
}

fn count_requests(node: &Node) -> usize {
    usize::from(node.snapshot().is_some()) + node.children.iter().map(count_requests).sum::<usize>()
}

fn fold(node: &mut Node) {
    node.expanded = false;
    node.children.iter_mut().for_each(fold);
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|found| extensions.iter().any(|it| it.eq_ignore_ascii_case(found)))
}

/// A string field, or `""`.
fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The first of `names` that is not blank.
fn first_of<'a>(names: &[&'a str], fallback: &'a str) -> &'a str {
    names
        .iter()
        .copied()
        .find(|name| !name.trim().is_empty())
        .unwrap_or(fallback)
}

/// An array field, or nothing.
fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// A value as it belongs in a table cell: a string without its quotes, `null`
/// as nothing, and anything else as JSON.
fn scalar(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// One table row as Postman, Insomnia and Apidog all spell it, give or take
/// `key`/`name`, `value`/`example` and `disabled`/`enable`.
fn key_value(row: &Value) -> KeyValue {
    let field = |names: [&str; 2]| {
        names
            .iter()
            .find_map(|name| row.get(name).filter(|value| !value.is_null()))
            .map(scalar)
            .unwrap_or_default()
    };
    let flag = |name: &str| row.get(name).and_then(Value::as_bool);
    let is_file = text(row, "type") == "file";
    KeyValue {
        enabled: flag("disabled") != Some(true) && flag("enable") != Some(false),
        key: field(["key", "name"]),
        // See this module's doc for why a file's path is dropped.
        value: if is_file {
            String::new()
        } else {
            field(["value", "example"])
        },
        kind: if is_file {
            FieldKind::File
        } else {
            FieldKind::Text
        },
        file_path: String::new(),
    }
}

/// Rows that go in the `Cookie` header, as that one header.
fn cookie_header(rows: &[KeyValue]) -> Option<KeyValue> {
    let pairs: Vec<String> = rows
        .iter()
        .filter(|row| row.is_effective())
        .map(|row| format!("{}={}", row.key, row.value))
        .collect();
    (!pairs.is_empty()).then(|| KeyValue::text("Cookie", pairs.join("; ")))
}

fn form_body(kind: BodyType, fields: Vec<KeyValue>) -> BodyDraft {
    BodyDraft {
        kind,
        fields,
        ..BodyDraft::default()
    }
}

/// A text body, its kind read off a media type (or a bare language name). With
/// neither, a document that opens like JSON is taken for it.
fn text_body(media: &str, text: impl Into<String>) -> BodyDraft {
    let text = text.into();
    let media = media.to_ascii_lowercase();
    let kind = if media.contains("json") {
        BodyType::Json
    } else if media.contains("html") {
        BodyType::Html
    } else if media.contains("xml") {
        BodyType::Xml
    } else if media.is_empty() && text.trim_start().starts_with(['{', '[']) {
        BodyType::Json
    } else {
        BodyType::Text
    };
    BodyDraft {
        kind,
        text,
        ..BodyDraft::default()
    }
}

/// States `media` in the headers when the body kind alone would send another.
fn keep_media_type(media: &str, body: &BodyDraft, headers: &mut Vec<KeyValue>) {
    let named = headers
        .iter()
        .any(|header| header.key.eq_ignore_ascii_case("content-type"));
    if body.kind.is_text()
        && !named
        && media.contains('/')
        && body.kind.content_type() != Some(media)
    {
        headers.push(KeyValue::text("Content-Type", media));
    }
}

/// Resolves `/:id` path segments, which dodo has no table for: the value the
/// file gives, or a `{{id}}` reference — which fails the send by name when it
/// is not defined, where a literal `:id` would reach the server.
fn fill_segments(url: &str, values: &[KeyValue]) -> String {
    let (path, query) = match url.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (url, None),
    };
    let path = path
        .split('/')
        .map(|segment| match segment.strip_prefix(':') {
            Some(name) if !name.is_empty() => values
                .iter()
                .find(|row| row.key == name && !row.value.is_empty())
                .map(|row| row.value.clone())
                .unwrap_or_else(|| format!("{{{{{name}}}}}")),
            _ => segment.to_string(),
        })
        .collect::<Vec<_>>()
        .join("/");
    match query {
        Some(query) => format!("{path}?{query}"),
        None => path,
    }
}

/// OpenAPI's `{id}` as dodo's `{{id}}`, leaving existing `{{…}}` alone.
fn double_braces(path: &str) -> String {
    path.replace("{{", "\u{1}")
        .replace("}}", "\u{2}")
        .replace('{', "{{")
        .replace('}', "}}")
        .replace('\u{1}', "{{")
        .replace('\u{2}', "}}")
}

#[cfg(test)]
mod tests;
