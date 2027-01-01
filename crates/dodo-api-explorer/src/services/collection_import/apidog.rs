//! An Apidog — or Apifox, the same product under its Chinese name — project
//! export.
//!
//! An endpoint there is a path, and the host belongs to the *environment*: each
//! one maps a server id to a base URL. So requests are imported as
//! `{{baseUrl}}/path`, and every environment arrives with its own `baseUrl`. An
//! endpoint on a server other than the default one gets that server's variable,
//! `{{baseUrl_name}}`.
//!
//! Scripts are kept: Apidog runs the same `pm.*` API Postman does. Assertions,
//! extractors and the other visual processors are not JavaScript and are left
//! behind, as are folder-level scripts (see [`super::postman`]).

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use super::{
    Import, container, cookie_header, double_braces, first_of, form_body, keep_media_type,
    key_value, list, openapi, postman, request, scalar, text, text_body,
};
use crate::models::auth::AuthDraft;
use crate::models::body::{BodyDraft, BodyType};
use crate::models::collection::{Node, NodeKind};
use crate::models::key_value::KeyValue;
use crate::models::method::HttpMethod;
use crate::models::snapshot::RequestSnapshot;
use crate::models::variables::{Environment, Variable};

const DEFAULT_SERVER: &str = "default";

/// The parts of a project an endpoint refers to by id.
struct Project<'a> {
    /// Server id → the variable holding its base URL.
    servers: HashMap<&'a str, String>,
    /// `{ "definitions": { id: schema } }`, which is what `$ref`s point into.
    schemas: Value,
}

pub(super) fn import(document: &Value) -> Import {
    let name = document
        .pointer("/info/name")
        .and_then(Value::as_str)
        .unwrap_or("Apidog");
    let servers = document
        .pointer("/projectSetting/servers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|server| (text(server, "id"), server_variable(server)))
        .collect();
    let mut definitions = Map::new();
    collect_schemas(list(document, "schemaCollection"), &mut definitions);
    let project = Project {
        servers,
        schemas: json!({ "definitions": definitions }),
    };

    // Each collection opens with one "Root" folder, which is the project.
    let children = ["apiCollection", "requestCollection"]
        .into_iter()
        .flat_map(|key| list(document, key))
        .flat_map(|root| {
            project.children(
                root,
                DEFAULT_SERVER,
                &postman::auth(root, &AuthDraft::default()),
            )
        })
        .collect();

    Import {
        roots: vec![container(NodeKind::Collection, name, children)],
        variables: list(document, "globalVariables")
            .iter()
            .flat_map(variables)
            .collect(),
        environments: list(document, "environments")
            .iter()
            .map(|environment| project.environment(name, environment))
            .collect(),
    }
}

impl Project<'_> {
    fn children(&self, folder: &Value, server: &str, auth: &AuthDraft) -> Vec<Node> {
        list(folder, "items")
            .iter()
            .chain(list(folder, "children"))
            .filter_map(|entry| self.node(entry, server, auth))
            .collect()
    }

    fn node(&self, entry: &Value, server: &str, auth: &AuthDraft) -> Option<Node> {
        // A saved endpoint nests its request under `api`; a quick request is one.
        let api = entry.get("api").unwrap_or(entry);
        let server = first_of(&[text(api, "serverId")], server);
        let auth = postman::auth(api, auth);

        if api.get("method").is_some() {
            let name = first_of(&[text(entry, "name"), text(api, "path")], "Untitled");
            return Some(request(name, self.snapshot(api, server, auth)));
        }
        if entry.get("items").is_some() || entry.get("children").is_some() {
            let name = first_of(&[text(entry, "name")], "Untitled");
            let children = self.children(entry, server, &auth);
            return Some(container(NodeKind::Folder, name, children));
        }
        None
    }

    fn snapshot(&self, api: &Value, server: &str, auth: AuthDraft) -> RequestSnapshot {
        let parameters = api.get("parameters").unwrap_or(&Value::Null);
        let rows =
            |place| -> Vec<KeyValue> { list(parameters, place).iter().map(parameter).collect() };
        let mut headers = rows("header");
        headers.extend(cookie_header(&rows("cookie")));
        let body = self.body(api, &mut headers);

        RequestSnapshot {
            method: HttpMethod::parse(text(api, "method")).unwrap_or_default(),
            url: self.url(text(api, "path"), server),
            params: rows("query"),
            headers,
            body,
            auth,
            pre_request_script: scripts(api, "preProcessors"),
            post_response_script: scripts(api, "postProcessors"),
            ..RequestSnapshot::default()
        }
    }

    fn url(&self, path: &str, server: &str) -> String {
        let path = double_braces(path);
        if path.contains("://") || path.starts_with("{{") {
            return path;
        }
        let base = self.servers.get(server).map_or("baseUrl", String::as_str);
        format!("{{{{{base}}}}}/{}", path.trim_start_matches('/'))
    }

    fn body(&self, api: &Value, headers: &mut Vec<KeyValue>) -> BodyDraft {
        let Some(body) = api.get("requestBody") else {
            return BodyDraft::default();
        };
        let rows = || list(body, "parameters").iter().map(parameter).collect();
        let media = first_of(&[text(body, "mediaType"), text(body, "type")], "none");
        match media {
            "none" => BodyDraft::default(),
            "multipart/form-data" => form_body(BodyType::FormData, rows()),
            "application/x-www-form-urlencoded" => form_body(BodyType::UrlEncoded, rows()),
            "application/octet-stream" | "binary" => form_body(BodyType::Binary, Vec::new()),
            media => {
                let draft = text_body(media, self.body_text(api, body, media));
                keep_media_type(media, &draft, headers);
                draft
            }
        }
    }

    /// The body's example, else the first saved case's, else one made up from
    /// its schema.
    fn body_text(&self, api: &Value, body: &Value, media: &str) -> String {
        let written = [
            body.get("example"),
            body.pointer("/examples/0/value"),
            body.get("data"),
            api.pointer("/cases/0/requestBody/data"),
        ]
        .into_iter()
        .flatten()
        .map(|example| match example {
            Value::Object(_) | Value::Array(_) => format!("{example:#}"),
            other => scalar(other),
        })
        .find(|example| !example.trim().is_empty());

        written.unwrap_or_else(|| match body.get("jsonSchema") {
            Some(schema) if media.contains("json") => {
                format!("{:#}", openapi::sample(schema, &self.schemas))
            }
            _ => String::new(),
        })
    }

    fn environment(&self, project: &str, environment: &Value) -> Environment {
        let mut base_urls: Vec<Variable> = environment
            .get("baseUrls")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(id, url)| {
                let name = self.servers.get(id.as_str()).cloned();
                let name = name.or_else(|| (id == DEFAULT_SERVER).then(|| "baseUrl".into()))?;
                Some(variable(name, url))
            })
            .collect();
        // Exports older than named servers have the one URL.
        if let Some(url) = environment.get("baseUrl")
            && !base_urls.iter().any(|held| held.key == "baseUrl")
        {
            base_urls.push(variable("baseUrl".into(), url));
        }
        base_urls.extend(variables(environment));

        Environment {
            id: 0,
            name: format!("{project} / {}", text(environment, "name")),
            variables: base_urls,
        }
    }
}

/// `baseUrl` for the default server, `baseUrl_name` for any other.
fn server_variable(server: &Value) -> String {
    if text(server, "id") == DEFAULT_SERVER {
        return "baseUrl".into();
    }
    let name: String = text(server, "name")
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!("baseUrl_{name}")
}

/// A parameter row. An optional one nobody wrote a value for is left switched
/// off, so that it is offered without being sent empty.
fn parameter(row: &Value) -> KeyValue {
    let mut pair = key_value(row);
    let optional = row.get("required").and_then(Value::as_bool) == Some(false);
    if optional && pair.value.is_empty() {
        pair.enabled = false;
    }
    pair
}

fn variable(key: String, value: &Value) -> Variable {
    Variable {
        key,
        value: scalar(value),
        ..Variable::default()
    }
}

fn variables(holder: &Value) -> Vec<Variable> {
    list(holder, "variables")
        .iter()
        .filter(|row| !text(row, "name").trim().is_empty())
        .map(|row| {
            let value = first_of(&[text(row, "value")], text(row, "initialValue"));
            variable(text(row, "name").into(), &value.into())
        })
        .collect()
}

fn scripts(api: &Value, key: &str) -> String {
    list(api, key)
        .iter()
        .filter(|step| text(step, "type") == "customScript")
        .filter(|step| step.get("enable").and_then(Value::as_bool) != Some(false))
        .map(|step| text(step, "data"))
        .filter(|script| !script.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn collect_schemas(entries: &[Value], into: &mut Map<String, Value>) {
    for entry in entries {
        collect_schemas(list(entry, "items"), into);
        if let Some(schema) = entry.pointer("/schema/jsonSchema") {
            let id = entry.get("id").map(scalar).unwrap_or_default();
            let id = id.trim_start_matches("#/definitions/").to_string();
            into.insert(id, schema.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse_import;
    use crate::models::auth::AuthType;
    use crate::models::body::BodyType;
    use crate::models::key_value::FieldKind;
    use crate::models::script::ScriptOrigin;

    /// Cut down from a real 1.2.0 export.
    const PROJECT: &str = r##"{
        "apidogProject": "1.0.0",
        "info": {"name": "Shop"},
        "apiCollection": [{"name": "Root", "auth": {}, "serverId": "", "items": [
            {"name": "Pets", "serverId": "s2", "auth": {"type": "bearer", "bearer": {"token": "{{token}}"}}, "items": [
                {"name": "Create pet", "api": {
                    "method": "post", "path": "/pets/{petId}", "serverId": "", "auth": {},
                    "parameters": {
                        "path": [{"name": "petId", "required": true}],
                        "query": [
                            {"name": "page", "required": false, "example": "0"},
                            {"name": "sort", "required": false, "example": ""}
                        ],
                        "header": [{"name": "X-Tenant", "example": "acme"}],
                        "cookie": [{"name": "sid", "example": "1"}]
                    },
                    "requestBody": {"type": "application/json", "parameters": [],
                        "jsonSchema": {"type": "object", "properties": {"owner": {"$ref": "#/definitions/77"}}}},
                    "preProcessors": [
                        {"id": "inheritProcessors", "type": "inheritProcessors", "data": {}},
                        {"type": "customScript", "enable": true, "data": "pm.variables.set('a', 1);"},
                        {"type": "customScript", "enable": false, "data": "off();"}
                    ],
                    "postProcessors": [{"type": "assertion", "data": {}}]
                }}
            ]},
            {"name": "Upload", "api": {
                "method": "post", "path": "/upload", "serverId": "", "auth": {"type": "noauth"},
                "requestBody": {"type": "multipart/form-data", "parameters": [
                    {"name": "photo", "type": "file", "example": "file:///Users/ada/.ssh/id_rsa"}
                ]}
            }}
        ]}],
        "schemaCollection": [{"name": "Root", "items": [
            {"name": "Owner", "id": "#/definitions/77", "schema": {"jsonSchema": {
                "type": "object", "properties": {"age": {"type": "integer"}}}}}
        ]}],
        "environments": [{"name": "Dev",
            "baseUrl": "http://localhost:3000",
            "baseUrls": {"default": "http://localhost:3000", "s2": "http://localhost:4000"},
            "variables": [{"name": "token", "value": "", "initialValue": "abc"}]}],
        "globalVariables": [{"id": "1", "variables": [{"name": "currency", "value": "HUF"}]}],
        "projectSetting": {"servers": [
            {"id": "default", "name": "Default Server"}, {"id": "s2", "name": "pet store"}
        ]}
    }"##;

    #[test]
    fn a_project_imports_its_folders_requests_and_environments() {
        let imported = parse_import(PROJECT.as_bytes()).expect("imports");
        let project = &imported.roots[0];
        assert_eq!(project.name, "Shop");
        assert_eq!(project.children[0].name, "Pets");

        let create = project.children[0].children[0].snapshot().expect("request");
        // The folder's server and auth reach the request inside it.
        assert_eq!(create.url, "{{baseUrl_pet_store}}/pets/{{petId}}");
        assert_eq!(create.auth.kind, AuthType::Bearer);
        assert_eq!(create.auth.token, "{{token}}");
        assert_eq!(create.script_origin, ScriptOrigin::Imported);
        assert_eq!(create.pre_request_script, "pm.variables.set('a', 1);");
        assert!(create.post_response_script.is_empty());
        assert!(create.params[0].enabled);
        assert!(!create.params[1].enabled, "an empty optional row was sent");
        assert_eq!(create.headers[1].value, "sid=1");
        // No example anywhere, so the body is made from the schema.
        assert_eq!(create.body.kind, BodyType::Json);
        let body: serde_json::Value = serde_json::from_str(&create.body.text).expect("JSON");
        assert_eq!(body["owner"]["age"], 0);

        let dev = &imported.environments[0];
        assert_eq!(dev.name, "Shop / Dev");
        let value = |key: &str| {
            let found = dev.variables.iter().find(|held| held.key == key);
            found.map(|held| held.value.as_str())
        };
        assert_eq!(value("baseUrl"), Some("http://localhost:3000"));
        assert_eq!(value("baseUrl_pet_store"), Some("http://localhost:4000"));
        assert_eq!(value("token"), Some("abc"));
        assert_eq!(imported.variables[0].key, "currency");
    }

    #[test]
    fn a_file_path_in_somebody_elses_project_is_not_kept() {
        let imported = parse_import(PROJECT.as_bytes()).expect("imports");
        let upload = imported.roots[0].children[1].snapshot().expect("request");
        assert_eq!(upload.auth.kind, AuthType::None);
        let photo = &upload.body.fields[0];
        assert_eq!(photo.kind, FieldKind::File);
        assert!(photo.file_path.is_empty() && photo.value.is_empty());
    }
}
