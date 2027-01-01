//! A Bruno collection: a folder holding `bruno.json` and one `.bru` file per
//! request, with `collection.bru` and `folder.bru` carrying what the requests
//! under them inherit and `environments/` holding the environments.
//!
//! A `.bru` file is a run of blocks opened by a name at the left margin and
//! closed by a bracket there, which is all [`blocks`] needs to know.
//!
//! Bruno's script API (`bru.`, `req.`, `res.`) is not Postman's, so its scripts
//! would fail — and a failing pre-request script stops the send. They are
//! imported commented out: nothing is lost, and nothing breaks.

use std::path::Path;

use serde_json::Value;

use super::{
    Import, ImportError, Inherited, MAX_DEPTH, container, fill_segments, first_of, form_body,
    has_extension, list_folder, postman, request, text, text_body,
};
use crate::models::auth::{ApiKeyLocation, AuthDraft, AuthType};
use crate::models::body::{BodyDraft, BodyType};
use crate::models::collection::{Node, NodeKind};
use crate::models::key_value::KeyValue;
use crate::models::method::HttpMethod;
use crate::models::snapshot::RequestSnapshot;
use crate::models::variables::{Environment, Variable};

/// The file that makes a folder a Bruno collection.
pub(super) const MANIFEST: &str = "bruno.json";

pub(super) fn import(dir: &Path, budget: &mut usize) -> Result<Import, ImportError> {
    let manifest: Value = serde_json::from_str(&read(&dir.join(MANIFEST))?)
        .map_err(|err| ImportError::new(err.to_string()))?;
    let folder_name = super::file_name(dir);
    let name = first_of(&[text(&manifest, "name")], &folder_name);

    // Optional, like every `folder.bru` below.
    let settings = blocks(&read(&dir.join("collection.bru")).unwrap_or_default());
    let inherited = inherited(&settings, &Inherited::default());
    let (children, variables) = folder(dir, &inherited, 0, budget)?;

    let mut environments = Vec::new();
    for entry in list_folder(&dir.join("environments"), budget).unwrap_or_default() {
        if has_extension(&entry.path, &["bru"]) {
            let stem = entry.path.file_stem().unwrap_or_default().to_string_lossy();
            environments.push(Environment {
                id: 0,
                name: format!("{name} / {stem}"),
                variables: environment_variables(&blocks(&read(&entry.path)?)),
            });
        }
    }

    let mut all = pre_request_variables(&settings);
    all.extend(variables);
    Ok(Import {
        roots: vec![container(NodeKind::Collection, name, children)],
        variables: all,
        environments,
    })
}

/// A folder's requests and subfolders in Bruno's own order, with the variables
/// its folders declare.
fn folder(
    dir: &Path,
    above: &Inherited,
    depth: usize,
    budget: &mut usize,
) -> Result<(Vec<Node>, Vec<Variable>), ImportError> {
    let mut children: Vec<(u64, Node)> = Vec::new();
    let mut variables = Vec::new();
    for entry in list_folder(dir, budget)? {
        let name = super::file_name(&entry.path);
        if entry.is_dir {
            if depth >= MAX_DEPTH || (depth == 0 && name == "environments") {
                continue;
            }
            let settings = blocks(&read(&entry.path.join("folder.bru")).unwrap_or_default());
            let inherited = inherited(&settings, above);
            let (nested, nested_variables) = folder(&entry.path, &inherited, depth + 1, budget)?;
            // Bruno folders hold assets too; one without requests is not ours.
            if !nested.is_empty() {
                variables.extend(pre_request_variables(&settings));
                variables.extend(nested_variables);
                let meta = pairs(&settings, "meta");
                let name = first_of(&[value(&meta, "name")], &name);
                children.push((sequence(&meta), container(NodeKind::Folder, name, nested)));
            }
        } else if has_extension(&entry.path, &["bru"])
            && name != "collection.bru"
            && name != "folder.bru"
        {
            let blocks = blocks(&read(&entry.path)?);
            let stem = entry.path.file_stem().unwrap_or_default().to_string_lossy();
            if let Some(node) = bru_request(&blocks, &stem, above) {
                children.push((sequence(&pairs(&blocks, "meta")), node));
            }
        }
    }
    // Stable, so entries without a sequence stay in name order at the end.
    children.sort_by_key(|(sequence, _)| *sequence);
    Ok((
        children.into_iter().map(|(_, node)| node).collect(),
        variables,
    ))
}

fn read(path: &Path) -> Result<String, ImportError> {
    std::fs::read_to_string(path)
        .map_err(|err| ImportError::new(format!("{}: {err}", super::file_name(path))))
}

/// A `.bru` file's blocks: each name with its lines, one indent removed.
type Blocks = Vec<(String, Vec<String>)>;

fn blocks(source: &str) -> Blocks {
    let mut blocks: Blocks = Vec::new();
    let mut open: Option<(&str, Vec<String>)> = None;
    for line in source.lines() {
        match &mut open {
            Some((_, lines)) => {
                if line.trim_end() == "}" || line.trim_end() == "]" {
                    blocks.extend(open.take().map(|(name, lines)| (name.to_string(), lines)));
                } else {
                    lines.push(line.strip_prefix("  ").unwrap_or(line).to_string());
                }
            }
            None => {
                let line = line.trim_end();
                open = line
                    .strip_suffix('{')
                    .or_else(|| line.strip_suffix('['))
                    .map(|name| (name.trim(), Vec::new()));
            }
        }
    }
    blocks
}

fn block<'a>(blocks: &'a Blocks, name: &str) -> &'a [String] {
    blocks
        .iter()
        .find(|(held, _)| held == name)
        .map(|(_, lines)| lines.as_slice())
        .unwrap_or_default()
}

/// A block read as `key: value` lines. `~` switches a row off, a key may be
/// quoted, and `'''` opens a value that runs over several lines.
fn pairs(blocks: &Blocks, name: &str) -> Vec<KeyValue> {
    let mut rows = Vec::new();
    let mut lines = block(blocks, name).iter();
    while let Some(line) = lines.next() {
        let line = line.trim();
        let (enabled, line) = match line.strip_prefix('~') {
            Some(rest) => (false, rest),
            None => (true, line),
        };
        let Some((key, value)) = split_pair(line) else {
            continue;
        };
        let mut value = value.to_string();
        if let Some(first) = value.strip_prefix("'''") {
            let mut long = vec![first.trim().to_string()];
            while !long.last().is_some_and(|line| line.ends_with("'''")) {
                let Some(next) = lines.next() else { break };
                long.push(next.trim().to_string());
            }
            value = long.join("\n").trim_end_matches("'''").trim().to_string();
        }
        rows.push(KeyValue {
            enabled,
            ..KeyValue::text(key, value)
        });
    }
    rows
}

fn split_pair(line: &str) -> Option<(String, &str)> {
    let Some(quoted) = line.strip_prefix('"') else {
        let (key, value) = line.split_once(':')?;
        return Some((key.trim().to_string(), value.trim()));
    };
    let mut key = String::new();
    let mut characters = quoted.char_indices();
    while let Some((at, character)) = characters.next() {
        match character {
            '\\' => key.extend(characters.next().map(|(_, escaped)| escaped)),
            '"' => {
                let value = quoted[at + 1..].trim_start().strip_prefix(':')?;
                return Some((key, value.trim()));
            }
            other => key.push(other),
        }
    }
    None
}

fn value<'a>(rows: &'a [KeyValue], key: &str) -> &'a str {
    rows.iter()
        .find(|row| row.key == key)
        .map_or("", |row| row.value.as_str())
}

fn sequence(meta: &[KeyValue]) -> u64 {
    value(meta, "seq").parse().unwrap_or(u64::MAX)
}

fn inherited(settings: &Blocks, above: &Inherited) -> Inherited {
    let auth_block = pairs(settings, "auth");
    Inherited {
        auth: auth(settings, value(&auth_block, "mode"), &above.auth),
        headers: above.headers_under(pairs(settings, "headers")),
    }
}

/// One request file, or `None` for a gRPC or WebSocket one.
fn bru_request(blocks: &Blocks, file_stem: &str, above: &Inherited) -> Option<Node> {
    let (method, verb) = blocks
        .iter()
        .find_map(|(name, _)| Some((HttpMethod::parse(name)?, name.as_str())))?;
    let call = pairs(blocks, verb);
    let meta = pairs(blocks, "meta");
    let tests = [
        script(blocks, "script:post-response"),
        script(blocks, "tests"),
    ];

    Some(request(
        first_of(&[value(&meta, "name")], file_stem),
        RequestSnapshot {
            method,
            url: fill_segments(value(&call, "url"), &pairs(blocks, "params:path")),
            // The URL already carries every enabled parameter.
            params: pairs(blocks, "params:query")
                .into_iter()
                .filter(|row| !row.enabled)
                .collect(),
            headers: above.headers_under(pairs(blocks, "headers")),
            body: body(blocks, value(&call, "body")),
            auth: auth(blocks, value(&call, "auth"), &above.auth),
            pre_request_script: script(blocks, "script:pre-request"),
            post_response_script: tests
                .into_iter()
                .filter(|script| !script.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n"),
            ..RequestSnapshot::default()
        },
    ))
}

fn body(blocks: &Blocks, kind: &str) -> BodyDraft {
    let written = |name: &str| block(blocks, name).join("\n");
    match kind {
        "" | "none" => BodyDraft::default(),
        "formUrlEncoded" => form_body(BodyType::UrlEncoded, pairs(blocks, "body:form-urlencoded")),
        "multipartForm" => {
            let rows = pairs(blocks, "body:multipart-form")
                .into_iter()
                .map(|row| match row.value.starts_with("@file(") {
                    // See the module above for why the path is dropped.
                    true => KeyValue {
                        enabled: row.enabled,
                        ..KeyValue::file(row.key, "")
                    },
                    false => row,
                })
                .collect();
            form_body(BodyType::FormData, rows)
        }
        "file" => form_body(BodyType::Binary, Vec::new()),
        "graphql" => postman::graphql_body(&written("body:graphql"), &written("body:graphql:vars")),
        kind => text_body(kind, written(&format!("body:{kind}"))),
    }
}

fn auth(blocks: &Blocks, mode: &str, inherited: &AuthDraft) -> AuthDraft {
    let fields = pairs(blocks, &format!("auth:{mode}"));
    let field = |name| value(&fields, name).to_string();
    match mode {
        "" | "inherit" => inherited.clone(),
        "bearer" | "oauth2" => AuthDraft {
            kind: AuthType::Bearer,
            token: field("token"),
            ..AuthDraft::default()
        },
        "basic" => AuthDraft {
            kind: AuthType::Basic,
            username: field("username"),
            password: field("password"),
            ..AuthDraft::default()
        },
        "apikey" => AuthDraft {
            kind: AuthType::ApiKey,
            key_name: field("key"),
            key_value: field("value"),
            key_location: if field("placement") == "queryparams" {
                ApiKeyLocation::Query
            } else {
                ApiKeyLocation::Header
            },
            ..AuthDraft::default()
        },
        _ => AuthDraft::default(),
    }
}

fn script(blocks: &Blocks, name: &str) -> String {
    block(blocks, name)
        .iter()
        .map(|line| format!("// {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn variable(row: KeyValue) -> Variable {
    Variable {
        key: row.key,
        value: row.value,
        enabled: row.enabled,
        secret: false,
    }
}

fn pre_request_variables(settings: &Blocks) -> Vec<Variable> {
    let rows = pairs(settings, "vars:pre-request");
    rows.into_iter().map(variable).collect()
}

/// An environment's variables. A secret one is exported by name alone, so it
/// arrives empty and marked, ready to be filled in.
fn environment_variables(blocks: &Blocks) -> Vec<Variable> {
    let mut variables: Vec<Variable> = pairs(blocks, "vars").into_iter().map(variable).collect();
    for line in block(blocks, "vars:secret") {
        let name = line.trim().trim_end_matches(',');
        if !name.is_empty() {
            variables.push(Variable {
                key: name.trim_start_matches('~').to_string(),
                enabled: !name.starts_with('~'),
                secret: true,
                ..Variable::default()
            });
        }
    }
    variables
}

#[cfg(test)]
mod tests {
    use super::{blocks, bru_request, environment_variables, pairs};
    use crate::models::auth::AuthType;
    use crate::models::body::BodyType;
    use crate::models::method::HttpMethod;
    use crate::services::collection_import::Inherited;

    const REQUEST: &str = r#"meta {
  name: Send SMS
  type: http
  seq: 1
  tags: [
    foo
  ]
}

post {
  url: https://api.example.com/send/:id?a=1
  body: json
  auth: bearer
}

params:query {
  a: 1
  ~"colon:parameter": hello
}

params:path {
  id: 123
}

auth:bearer {
  token: {{token}}
}

body:json {
  {
    "hello": "world"
  }
}

script:pre-request {
  bru.setVar('a', 1);
}
"#;

    #[test]
    fn a_request_file_is_read_block_by_block() {
        let node = bru_request(&blocks(REQUEST), "file", &Inherited::default()).expect("request");
        assert_eq!(node.name, "Send SMS");
        let sms = node.snapshot().expect("request");
        assert_eq!(sms.method, HttpMethod::Post);
        assert_eq!(sms.url, "https://api.example.com/send/123?a=1");
        assert_eq!(sms.params.len(), 1, "an enabled parameter was doubled");
        assert_eq!(sms.params[0].key, "colon:parameter");
        assert_eq!(sms.auth.kind, AuthType::Bearer);
        assert_eq!(sms.auth.token, "{{token}}");
        assert_eq!(sms.body.kind, BodyType::Json);
        assert_eq!(sms.body.text, "{\n  \"hello\": \"world\"\n}");
        assert_eq!(sms.pre_request_script, "// bru.setVar('a', 1);");
    }

    #[test]
    fn a_value_may_run_over_several_lines() {
        let blocks = blocks("vars {\n  a: '''\n    one\n    two\n  '''\n  b: 2\n}\n");
        let rows = pairs(&blocks, "vars");
        assert_eq!(rows[0].value, "one\ntwo");
        assert_eq!(rows[1].value, "2");
    }

    #[test]
    fn a_secret_variable_arrives_named_and_empty() {
        let blocks = blocks("vars {\n  host: x\n}\nvars:secret [\n  token,\n  key\n]\n");
        let variables = environment_variables(&blocks);
        assert_eq!(variables.len(), 3);
        assert_eq!(variables[1].key, "token");
        assert!(variables[1].secret && variables[1].value.is_empty());
    }
}
