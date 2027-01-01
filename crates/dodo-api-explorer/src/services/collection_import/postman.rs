//! A Postman v2 collection (`{ "info", "item" }`).
//!
//! # A collection brings its scripts with it
//!
//! Postman keeps scripts in `event` arrays — `listen: "prerequest"` and
//! `listen: "test"`, each with `script.exec` as an array of lines. They are
//! joined with newlines into the `pre_request_script` / `post_response_script`
//! fields of the snapshot, behind the consent gate like every imported script.
//!
//! **Folder- and collection-level events are not read.** They would need script
//! *inheritance* — a request running its folder's `prerequest` before its own —
//! and inheritance is a semantic dodo does not have. Reading them into a place
//! nothing executes would be the same silent lie in a new location; leaving
//! them unread is at least honest, and `report.md` §3.4a records where they go
//! when inheritance arrives. Folder- and collection-level *auth* is read,
//! because that one can be resolved into each request at import time.
//!
//! # A collection brings its variables with it
//!
//! A Postman collection may carry a top-level `variable` array, and every
//! `{{baseUrl}}` in its requests refers to it, so those are filed into the
//! collection scope. A folder-level `variable` array is not a Postman concept;
//! there is nowhere for one to come from.

use serde_json::{Value, json};

use super::{
    Import, Inherited, container, fill_segments, first_of, form_body, key_value, list, request,
    scalar, text, text_body,
};
use crate::models::auth::{ApiKeyLocation, AuthDraft, AuthType};
use crate::models::body::{BodyDraft, BodyType};
use crate::models::collection::{Node, NodeKind};
use crate::models::key_value::KeyValue;
use crate::models::method::HttpMethod;
use crate::models::snapshot::RequestSnapshot;
use crate::services::environment_import::postman_variable;

pub(super) fn import(collection: &Value) -> Import {
    let name = collection
        .pointer("/info/name")
        .and_then(Value::as_str)
        .unwrap_or("Imported collection");
    let inherited = Inherited {
        auth: auth(collection, &AuthDraft::default()),
        ..Inherited::default()
    };
    let children = list(collection, "item")
        .iter()
        .map(|entry| item(entry, &inherited))
        .collect();

    Import {
        roots: vec![container(NodeKind::Collection, name, children)],
        variables: list(collection, "variable")
            .iter()
            .map(postman_variable)
            .filter(|variable| !variable.key.trim().is_empty())
            .collect(),
        ..Import::default()
    }
}

/// A Postman item is a folder if it has a nested `item`, otherwise a request.
fn item(entry: &Value, inherited: &Inherited) -> Node {
    let name = first_of(&[text(entry, "name")], "Untitled");

    if let Some(nested) = entry.get("item").and_then(Value::as_array) {
        let inherited = Inherited {
            auth: auth(entry, &inherited.auth),
            ..Inherited::default()
        };
        let children = nested.iter().map(|entry| item(entry, &inherited)).collect();
        return container(NodeKind::Folder, name, children);
    }

    let mut snapshot = entry
        .get("request")
        .map(|request| snapshot(request, &inherited.auth))
        .unwrap_or_default();
    snapshot.pre_request_script = event(entry, "prerequest");
    snapshot.post_response_script = event(entry, "test");
    request(name, snapshot)
}

fn snapshot(request: &Value, inherited: &AuthDraft) -> RequestSnapshot {
    let url = request.get("url").unwrap_or(&Value::Null);
    let raw = url.as_str().unwrap_or_else(|| text(url, "raw"));
    let segments: Vec<KeyValue> = list(url, "variable").iter().map(key_value).collect();
    let headers: Vec<KeyValue> = list(request, "header").iter().map(key_value).collect();

    RequestSnapshot {
        method: HttpMethod::parse(text(request, "method")).unwrap_or_default(),
        url: fill_segments(raw, &segments),
        // `raw` already carries every enabled parameter.
        params: list(url, "query")
            .iter()
            .map(key_value)
            .filter(|row| !row.enabled)
            .collect(),
        body: request
            .get("body")
            .map(|entry| body(entry, &headers))
            .unwrap_or_default(),
        auth: auth(request, inherited),
        headers,
        ..RequestSnapshot::default()
    }
}

fn body(body: &Value, headers: &[KeyValue]) -> BodyDraft {
    let rows = |key| list(body, key).iter().map(key_value).collect();
    match text(body, "mode") {
        "raw" => {
            let language = body
                .pointer("/options/raw/language")
                .and_then(Value::as_str)
                .unwrap_or_default();
            // Exports older than the `options` field say it in the header.
            let header = headers
                .iter()
                .find(|header| header.key.eq_ignore_ascii_case("content-type"))
                .map_or("", |header| header.value.as_str());
            text_body(first_of(&[language, header], ""), text(body, "raw"))
        }
        "urlencoded" => form_body(BodyType::UrlEncoded, rows("urlencoded")),
        "formdata" => form_body(BodyType::FormData, rows("formdata")),
        "file" => form_body(BodyType::Binary, Vec::new()),
        "graphql" => {
            let graphql = body.get("graphql").unwrap_or(&Value::Null);
            graphql_body(text(graphql, "query"), text(graphql, "variables"))
        }
        _ => BodyDraft::default(),
    }
}

/// A GraphQL request as the JSON document it is sent as.
pub(super) fn graphql_body(query: &str, variables: &str) -> BodyDraft {
    let variables = serde_json::from_str(variables).unwrap_or_else(|_| json!({}));
    let document = json!({ "query": query, "variables": variables });
    text_body("json", format!("{document:#}"))
}

/// The `auth` of a request, folder or collection, or `inherited` when it has
/// none of its own. Apidog writes the same shape.
///
/// A scheme's fields are a list of `{key, value}` in Postman v2.1 and a plain
/// object in v2.0. OAuth 2.0 arrives as a bearer token, which is what it puts
/// on the wire; a scheme dodo cannot perform arrives as none.
pub(super) fn auth(holder: &Value, inherited: &AuthDraft) -> AuthDraft {
    let Some(auth) = holder.get("auth").filter(|auth| auth.get("type").is_some()) else {
        return inherited.clone();
    };
    let scheme = text(auth, "type");
    let field = |name: &str| {
        match auth.get(scheme) {
            Some(Value::Array(rows)) => rows
                .iter()
                .find(|row| text(row, "key") == name)
                .and_then(|row| row.get("value")),
            Some(fields) => fields.get(name),
            None => None,
        }
        .map(scalar)
        .unwrap_or_default()
    };

    match scheme {
        "bearer" | "oauth2" => AuthDraft {
            kind: AuthType::Bearer,
            token: field(if scheme == "bearer" {
                "token"
            } else {
                "accessToken"
            }),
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
            key_location: if field("in") == "query" {
                ApiKeyLocation::Query
            } else {
                ApiKeyLocation::Header
            },
            ..AuthDraft::default()
        },
        _ => AuthDraft::default(),
    }
}

/// One `event` entry's script, as a single string.
///
/// `script.exec` is an array of lines in every export Postman writes, but the
/// format also permits a bare string, so both are read. Blank and non-string
/// entries are dropped rather than rendered as `null`.
fn event(item: &Value, listen: &str) -> String {
    let Some(events) = item.get("event").and_then(Value::as_array) else {
        return String::new();
    };

    let Some(script) = events
        .iter()
        .find(|event| event.get("listen").and_then(Value::as_str) == Some(listen))
        .and_then(|event| event.get("script"))
    else {
        return String::new();
    };

    match script.get("exec") {
        Some(Value::String(source)) => source.clone(),
        Some(Value::Array(lines)) => lines
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse_import;
    use crate::models::auth::AuthType;
    use crate::models::body::BodyType;
    use crate::models::collection::NodeKind;
    use crate::models::key_value::FieldKind;
    use crate::models::method::HttpMethod;
    use crate::models::script::ScriptOrigin;

    #[test]
    fn dodos_own_saved_format_imports() {
        let json = r#"[
            {"id":3,"name":"APIs","kind":"Collection","children":[
                {"id":4,"name":"Ping","kind":{"Request":{"method":"Get","url":"https://x/ping"}},"children":[]}
            ]}
        ]"#;
        let imported = parse_import(json.as_bytes()).expect("imports");
        assert_eq!(imported.roots.len(), 1);
        assert_eq!(imported.roots[0].name, "APIs");
        assert_eq!(
            imported.roots[0].children[0]
                .snapshot()
                .map(|s| s.url.as_str()),
            Some("https://x/ping")
        );
        assert!(imported.variables.is_empty());
    }

    #[test]
    fn a_postman_collection_imports_folders_and_requests() {
        let json = r#"{
            "info": {"name": "My API"},
            "item": [
                {"name": "Auth", "item": [
                    {"name": "Login", "request": {
                        "method": "POST",
                        "url": {"raw": "https://api.example.com/login"},
                        "header": [{"key": "Accept", "value": "application/json"}]
                    }}
                ]},
                {"name": "Health", "request": {"method": "GET", "url": "https://api.example.com/health"}}
            ]
        }"#;
        let imported = parse_import(json.as_bytes()).expect("imports");
        assert_eq!(imported.roots.len(), 1);
        let collection = &imported.roots[0];
        assert_eq!(collection.name, "My API");
        assert!(matches!(collection.kind, NodeKind::Collection));

        let folder = &collection.children[0];
        assert_eq!(folder.name, "Auth");
        assert!(matches!(folder.kind, NodeKind::Folder));

        let login = folder.children[0].snapshot().expect("a request");
        assert_eq!(login.method, HttpMethod::Post);
        assert_eq!(login.url, "https://api.example.com/login");
        assert_eq!(login.headers[0].key, "Accept");

        let health = collection.children[1].snapshot().expect("a request");
        assert_eq!(health.method, HttpMethod::Get);
        assert_eq!(health.url, "https://api.example.com/health");
    }

    #[test]
    fn a_postman_requests_event_scripts_are_read_rather_than_discarded() {
        // The silent data loss this round fixes: `event` was never looked at,
        // so every script in every imported collection was dropped.
        let json = r#"{
            "info": {"name": "My API"},
            "item": [
                {"name": "Login", "request": {"method": "POST", "url": "https://x/login"},
                 "event": [
                    {"listen": "prerequest", "script": {"type": "text/javascript", "exec": [
                        "pm.variables.set(\"now\", Date.now());",
                        "console.log('ready');"
                    ]}},
                    {"listen": "test", "script": {"exec": ["pm.test('ok', function () {});"]}}
                 ]}
            ]
        }"#;
        let imported = parse_import(json.as_bytes()).expect("imports");
        let login = imported.roots[0].children[0].snapshot().expect("a request");

        assert_eq!(
            login.pre_request_script,
            "pm.variables.set(\"now\", Date.now());\nconsole.log('ready');"
        );
        assert_eq!(login.post_response_script, "pm.test('ok', function () {});");
    }

    #[test]
    fn everything_imported_is_marked_as_somebody_elses_code() {
        // The marking is what puts an imported script behind the consent gate,
        // and it applies whether or not the request carries one.
        let json = r#"{
            "info": {"name": "My API"},
            "item": [
                {"name": "With", "request": {"method": "GET", "url": "https://x/a"},
                 "event": [{"listen": "prerequest", "script": {"exec": ["console.log(1);"]}}]},
                {"name": "Without", "request": {"method": "GET", "url": "https://x/b"}}
            ]
        }"#;
        let imported = parse_import(json.as_bytes()).expect("imports");
        for child in &imported.roots[0].children {
            assert_eq!(
                child.snapshot().expect("a request").script_origin,
                ScriptOrigin::Imported,
                "{} was not marked as imported",
                child.name
            );
        }
    }

    #[test]
    fn an_event_script_may_also_be_a_bare_string() {
        // Rarer than the array form, but the format permits it.
        let json = r#"{
            "info": {"name": "My API"},
            "item": [
                {"name": "One", "request": {"method": "GET", "url": "https://x/a"},
                 "event": [{"listen": "prerequest", "script": {"exec": "console.log(1);"}}]}
            ]
        }"#;
        let imported = parse_import(json.as_bytes()).expect("imports");
        assert_eq!(
            imported.roots[0].children[0]
                .snapshot()
                .expect("a request")
                .pre_request_script,
            "console.log(1);"
        );
    }

    #[test]
    fn a_request_with_no_events_imports_with_empty_scripts() {
        let json = r#"{
            "info": {"name": "My API"},
            "item": [
                {"name": "Bare", "request": {"method": "GET", "url": "https://x/a"}},
                {"name": "Other listener", "request": {"method": "GET", "url": "https://x/b"},
                 "event": [{"listen": "somethingElse", "script": {"exec": ["nope"]}}]}
            ]
        }"#;
        let imported = parse_import(json.as_bytes()).expect("imports");
        for child in &imported.roots[0].children {
            let snapshot = child.snapshot().expect("a request");
            assert!(snapshot.pre_request_script.is_empty());
            assert!(snapshot.post_response_script.is_empty());
        }
    }

    #[test]
    fn dodos_own_format_keeps_whatever_origin_it_was_saved_with() {
        // Re-importing dodo's own export must not relabel a request the user
        // wrote here as somebody else's code — nor launder one that was.
        let json = r#"[
            {"id":1,"name":"C","kind":"Collection","children":[
                {"id":2,"name":"Mine","kind":{"Request":{"method":"Get","url":"https://x/a"}},"children":[]},
                {"id":3,"name":"Theirs","kind":{"Request":{"method":"Get","url":"https://x/b","script_origin":"Imported"}},"children":[]}
            ]}
        ]"#;
        let imported = parse_import(json.as_bytes()).expect("imports");
        let children = &imported.roots[0].children;
        assert_eq!(
            children[0].snapshot().expect("a request").script_origin,
            ScriptOrigin::Authored
        );
        assert_eq!(
            children[1].snapshot().expect("a request").script_origin,
            ScriptOrigin::Imported
        );
    }

    #[test]
    fn a_collections_own_variable_array_is_imported_alongside_its_requests() {
        let json = r#"{
            "info": {"name": "My API"},
            "item": [{"name": "Health", "request": {"method": "GET", "url": "{{baseUrl}}/health"}}],
            "variable": [
                {"key": "baseUrl", "value": "https://api.example.com", "type": "string"},
                {"key": "apiKey", "value": "abc", "type": "secret"},
                {"key": "  ", "value": "dropped"}
            ]
        }"#;
        let imported = parse_import(json.as_bytes()).expect("imports");

        // The request survives with its reference intact, unsubstituted.
        let health = imported.roots[0].children[0].snapshot().expect("a request");
        assert_eq!(health.url, "{{baseUrl}}/health");

        // …and the variables it refers to came with it.
        assert_eq!(imported.variables.len(), 2, "an unnamed row was kept");
        assert_eq!(imported.variables[0].key, "baseUrl");
        assert_eq!(imported.variables[0].value, "https://api.example.com");
        assert!(imported.variables[0].enabled);
        assert!(!imported.variables[0].secret);
        assert!(imported.variables[1].secret);
    }

    #[test]
    fn a_request_keeps_its_body_and_the_auth_above_it() {
        let json = r#"{
            "info": {"name": "My API"},
            "auth": {"type": "bearer", "bearer": [{"key": "token", "value": "{{token}}"}]},
            "item": [{"name": "Folder", "item": [
                {"name": "Raw", "request": {"method": "POST",
                    "url": {"raw": "https://x/:id?a=1",
                        "query": [{"key": "a", "value": "1"}, {"key": "b", "value": "2", "disabled": true}],
                        "variable": [{"key": "id", "value": "7"}]},
                    "body": {"mode": "raw", "raw": "{\"a\": 1}", "options": {"raw": {"language": "json"}}}}},
                {"name": "Form", "request": {"method": "POST", "url": "https://x", "auth": {"type": "noauth"},
                    "body": {"mode": "formdata", "formdata": [
                        {"key": "note", "value": "hi", "type": "text"},
                        {"key": "photo", "type": "file", "src": "/Users/ada/.ssh/id_rsa"}]}}},
                {"name": "GraphQL", "request": {"method": "POST", "url": "https://x",
                    "body": {"mode": "graphql", "graphql": {"query": "{ me }", "variables": "{\"n\": 1}"}}}}
            ]}]
        }"#;
        let imported = parse_import(json.as_bytes()).expect("imports");
        let child = |n: usize| imported.roots[0].children[0].children[n].snapshot();

        let raw = child(0).expect("a request");
        assert_eq!(raw.url, "https://x/7?a=1");
        assert_eq!(raw.params.len(), 1, "an enabled parameter was doubled");
        assert_eq!(raw.auth.token, "{{token}}");
        assert_eq!(raw.body.kind, BodyType::Json);
        assert_eq!(raw.body.text, "{\"a\": 1}");

        let form = child(1).expect("a request");
        assert_eq!(form.auth.kind, AuthType::None);
        assert_eq!(form.body.fields[0].value, "hi");
        // Another person's path is never ours to upload.
        assert_eq!(form.body.fields[1].kind, FieldKind::File);
        assert!(form.body.fields[1].file_path.is_empty());

        let graphql = child(2).expect("a request");
        assert!(graphql.body.text.contains("\"n\": 1"));
    }

    #[test]
    fn a_collection_with_no_variable_array_imports_none() {
        let json = r#"{"info": {"name": "X"}, "item": []}"#;
        assert!(
            parse_import(json.as_bytes())
                .expect("imports")
                .variables
                .is_empty()
        );
    }

    #[test]
    fn an_unrecognized_shape_is_a_reported_error() {
        assert!(parse_import(b"\"just a string\"").is_err());
        assert!(parse_import(b"not json at all").is_err());
    }
}
