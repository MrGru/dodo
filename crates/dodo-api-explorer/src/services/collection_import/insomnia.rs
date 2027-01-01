//! An Insomnia export: the v4 JSON one (a flat list of resources pointing at
//! their parents) and the v5 YAML one (a nested collection).
//!
//! v4 is rearranged into v5's nesting first, so there is one walk.
//!
//! Insomnia's base environment is always active and the others override it,
//! which is exactly dodo's collection scope under its environments — so that is
//! where each goes. Variables set on a folder join the collection scope too.
//!
//! Two spellings are translated: `{{ _.name }}` becomes `{{name}}`, and in a
//! script `insomnia.` becomes `pm.`, the API Insomnia modelled its own on.
//! Template tags (`{% response … %}`) have no equivalent and are left as they
//! are. gRPC, WebSocket and Socket.IO requests are not imported.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::{
    Import, Inherited, MAX_DEPTH, container, fill_segments, first_of, form_body, key_value, list,
    request, scalar, text, text_body,
};
use crate::models::auth::{ApiKeyLocation, AuthDraft, AuthType};
use crate::models::body::{BodyDraft, BodyType};
use crate::models::collection::{Node, NodeKind};
use crate::models::key_value::KeyValue;
use crate::models::method::HttpMethod;
use crate::models::snapshot::RequestSnapshot;
use crate::models::variables::{Environment, Variable};

pub(super) fn recognizes(document: &Value) -> bool {
    is_v4(document) || text(document, "type").starts_with("collection.insomnia.rest/")
}

fn is_v4(document: &Value) -> bool {
    text(document, "_type") == "export" && document.get("resources").is_some()
}

pub(super) fn import(mut document: Value) -> Import {
    translate(&mut document);
    let workspaces = if is_v4(&document) {
        nest(&document)
    } else {
        vec![document]
    };

    let mut import = Import::default();
    for workspace in &workspaces {
        let name = first_of(&[text(workspace, "name")], "Insomnia");
        let inherited = inherited(workspace, &Inherited::default());
        let children = list(workspace, "collection")
            .iter()
            .filter_map(|entry| node(entry, &inherited, &mut import.variables))
            .collect();
        import
            .roots
            .push(container(NodeKind::Collection, name, children));

        if let Some(base) = workspace.get("environments") {
            flatten("", base.get("data"), &mut import.variables);
            for environment in list(base, "subEnvironments") {
                let mut variables = Vec::new();
                flatten("", environment.get("data"), &mut variables);
                import.environments.push(Environment {
                    id: 0,
                    name: format!("{name} / {}", text(environment, "name")),
                    variables,
                });
            }
        }
    }
    import
}

/// Rewrites `{{ _.name }}` as `{{name}}` in every string of the document.
fn translate(value: &mut Value) {
    match value {
        Value::String(text) if text.contains("{{") => {
            let mut pieces = text.split("{{");
            let mut plain = pieces.next().unwrap_or_default().to_string();
            for piece in pieces {
                plain.push_str("{{");
                match piece.split_once("}}") {
                    Some((name, rest)) => {
                        let name = name.trim();
                        plain.push_str(name.strip_prefix("_.").unwrap_or(name));
                        plain.push_str("}}");
                        plain.push_str(rest);
                    }
                    None => plain.push_str(piece),
                }
            }
            *text = plain;
        }
        Value::Array(items) => items.iter_mut().for_each(translate),
        Value::Object(fields) => fields.values_mut().for_each(translate),
        _ => {}
    }
}

/// v4's flat resources as v5 workspaces.
fn nest(document: &Value) -> Vec<Value> {
    let resources = list(document, "resources");
    let mut children: HashMap<&str, Vec<&Value>> = HashMap::new();
    for resource in resources {
        children
            .entry(text(resource, "parentId"))
            .or_default()
            .push(resource);
    }
    for siblings in children.values_mut() {
        siblings.sort_by(|a, b| {
            let key = |it: &Value| it.get("metaSortKey").and_then(Value::as_f64).unwrap_or(0.);
            key(a).total_cmp(&key(b))
        });
    }

    resources
        .iter()
        .filter(|resource| text(resource, "_type") == "workspace")
        .map(|workspace| {
            let id = text(workspace, "_id");
            let mut nested = workspace.clone();
            nested["collection"] = Value::Array(nest_under(id, &children, 0));
            if let Some(base) = of_kind(id, "environment", &children).next() {
                let mut environments = base.clone();
                environments["subEnvironments"] =
                    of_kind(text(base, "_id"), "environment", &children)
                        .cloned()
                        .collect();
                nested["environments"] = environments;
            }
            nested
        })
        .collect()
}

fn of_kind<'a>(
    parent: &str,
    kind: &'a str,
    children: &HashMap<&str, Vec<&'a Value>>,
) -> impl Iterator<Item = &'a Value> {
    let found = children.get(parent).cloned().unwrap_or_default();
    found
        .into_iter()
        .filter(move |child| text(child, "_type") == kind)
}

/// The folders and requests under `parent`. The depth limit is what stops a
/// file whose folders contain each other.
fn nest_under(parent: &str, children: &HashMap<&str, Vec<&Value>>, depth: usize) -> Vec<Value> {
    if depth > MAX_DEPTH {
        return Vec::new();
    }
    children
        .get(parent)
        .into_iter()
        .flatten()
        .filter_map(|child| match text(child, "_type") {
            "request" => Some((*child).clone()),
            "request_group" => {
                let mut folder = (*child).clone();
                let nested = nest_under(text(child, "_id"), children, depth + 1);
                folder["children"] = Value::Array(nested);
                Some(folder)
            }
            _ => None,
        })
        .collect()
}

fn inherited(holder: &Value, above: &Inherited) -> Inherited {
    let own = list(holder, "headers").iter().map(key_value).collect();
    Inherited {
        auth: auth(holder, &above.auth),
        headers: above.headers_under(own),
    }
}

fn node(entry: &Value, above: &Inherited, variables: &mut Vec<Variable>) -> Option<Node> {
    let name = first_of(&[text(entry, "name"), text(entry, "url")], "Untitled");
    if entry.get("children").is_some() {
        flatten("", entry.get("environment"), variables);
        let inherited = inherited(entry, above);
        let children = list(entry, "children")
            .iter()
            .filter_map(|entry| node(entry, &inherited, variables))
            .collect();
        return Some(container(NodeKind::Folder, name, children));
    }

    // Only an HTTP request has a method; the streaming kinds do not.
    let method = entry.get("method").and_then(Value::as_str)?;
    let rows = |key| -> Vec<KeyValue> { list(entry, key).iter().map(key_value).collect() };
    let script = |old: &str, new: &str| {
        let source = entry.pointer(new).or_else(|| entry.get(old));
        let source = source.and_then(Value::as_str).unwrap_or_default();
        source.replace("insomnia.", "pm.")
    };
    let inherited = inherited(entry, above);
    Some(request(
        name,
        RequestSnapshot {
            method: HttpMethod::parse(method).unwrap_or_default(),
            url: fill_segments(text(entry, "url"), &rows("pathParameters")),
            params: rows("parameters"),
            headers: inherited.headers,
            body: entry.get("body").map(body).unwrap_or_default(),
            auth: inherited.auth,
            pre_request_script: script("preRequestScript", "/scripts/preRequest"),
            post_response_script: script("afterResponseScript", "/scripts/afterResponse"),
            ..RequestSnapshot::default()
        },
    ))
}

fn body(body: &Value) -> BodyDraft {
    let rows = || list(body, "params").iter().map(key_value).collect();
    match text(body, "mimeType") {
        "multipart/form-data" => form_body(BodyType::FormData, rows()),
        "application/x-www-form-urlencoded" => form_body(BodyType::UrlEncoded, rows()),
        _ if body.get("fileName").is_some() => form_body(BodyType::Binary, Vec::new()),
        // The text of a GraphQL body is already the JSON document it is sent as.
        "application/graphql" => text_body("json", text(body, "text")),
        _ if text(body, "text").is_empty() => BodyDraft::default(),
        media => text_body(media, text(body, "text")),
    }
}

fn auth(holder: &Value, inherited: &AuthDraft) -> AuthDraft {
    let Some(auth) = holder
        .get("authentication")
        .filter(|auth| auth.get("type").is_some())
    else {
        return inherited.clone();
    };
    if auth.get("disabled") == Some(&Value::Bool(true)) {
        return AuthDraft::default();
    }
    let field = |name| text(auth, name).to_string();
    match text(auth, "type") {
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
            key_location: if text(auth, "addTo") == "queryParams" {
                ApiKeyLocation::Query
            } else {
                ApiKeyLocation::Header
            },
            ..AuthDraft::default()
        },
        _ => AuthDraft::default(),
    }
}

/// An environment's data as rows, a nested object's under dotted names — which
/// is how a template refers to them.
fn flatten(prefix: &str, data: Option<&Value>, into: &mut Vec<Variable>) {
    let empty = Map::new();
    let fields = data.and_then(Value::as_object).unwrap_or(&empty);
    for (name, value) in fields {
        let key = format!("{prefix}{name}");
        if value.is_object() {
            flatten(&format!("{key}."), Some(value), into);
        } else {
            into.push(Variable {
                key,
                value: scalar(value),
                ..Variable::default()
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::parse_import;
    use crate::models::auth::AuthType;
    use crate::models::body::BodyType;

    const V5: &str = r#"
type: collection.insomnia.rest/5.0
name: Store
collection:
  - name: Orders
    headers:
      - {name: X-Tenant, value: "{{ _.tenant }}"}
      - {name: Accept, value: "*/*"}
    authentication: {type: bearer, token: "{{ _.auth.token }}"}
    children:
      - name: Get order
        url: "{{ _.base }}/orders/:orderId"
        method: GET
        headers:
          - {name: accept, value: application/json}
        authentication: {}
        pathParameters:
          - {name: orderId, value: "17"}
        scripts:
          afterResponse: insomnia.test('ok', () => {});
  - name: Say hello
    url: grpcb.in:9000
    protoMethodName: /hello
environments:
  name: Base
  data: {base: "https://x", auth: {token: abc}}
  subEnvironments:
    - {name: dev, data: {base: "http://localhost"}}
"#;

    #[test]
    fn a_v5_collection_imports_with_what_its_folders_hand_down() {
        let imported = parse_import(V5.as_bytes()).expect("imports");
        let store = &imported.roots[0];
        assert_eq!(store.children.len(), 1, "a gRPC request was imported");

        let get = store.children[0].children[0].snapshot().expect("request");
        assert_eq!(get.url, "{{base}}/orders/17");
        assert_eq!(get.auth.kind, AuthType::Bearer);
        assert_eq!(get.auth.token, "{{auth.token}}");
        let headers: Vec<_> = get.headers.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(headers, ["accept", "X-Tenant"]);
        assert_eq!(get.post_response_script, "pm.test('ok', () => {});");

        let variables: Vec<_> = imported.variables.iter().map(|it| &*it.key).collect();
        assert_eq!(variables, ["base", "auth.token"]);
        assert_eq!(imported.environments[0].name, "Store / dev");
    }

    #[test]
    fn a_v4_export_is_nested_by_parent() {
        let json = json!({"_type": "export", "__export_format": 4, "resources": [
            {"_id": "r1", "_type": "request", "parentId": "f1", "name": "Login", "method": "POST",
             "url": "{{ _.base }}/login",
             "body": {"mimeType": "application/json", "text": "{}"}},
            {"_id": "f1", "_type": "request_group", "parentId": "w1", "name": "Auth"},
            {"_id": "w1", "_type": "workspace", "name": "API"},
            {"_id": "e1", "_type": "environment", "parentId": "w1", "data": {"base": "https://x"}},
            {"_id": "e2", "_type": "environment", "parentId": "e1", "name": "dev", "data": {}}
        ]});
        let imported = parse_import(json.to_string().as_bytes()).expect("imports");
        let login = &imported.roots[0].children[0].children[0];
        assert_eq!(login.name, "Login");
        let login = login.snapshot().expect("request");
        assert_eq!(login.url, "{{base}}/login");
        assert_eq!(login.body.kind, BodyType::Json);
        assert_eq!(imported.variables[0].key, "base");
        assert_eq!(imported.environments.len(), 1);
    }

    #[test]
    fn v4_folders_that_contain_each_other_do_not_hang() {
        let json = json!({"_type": "export", "resources": [
            {"_id": "w", "_type": "workspace", "parentId": "b", "name": "W"},
            {"_id": "w", "_type": "request_group", "parentId": "w", "name": "loop"}
        ]});
        assert!(parse_import(json.to_string().as_bytes()).is_ok());
    }
}
