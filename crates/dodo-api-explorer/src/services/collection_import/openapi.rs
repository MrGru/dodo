//! An OpenAPI 3 or Swagger 2 document, as one collection with a folder per tag.
//!
//! This is also the widest door in: Apidog, Stoplight, SwaggerHub and most
//! server frameworks export it.
//!
//! The server's URL is written into each request rather than into a `baseUrl`
//! variable, because dodo has one collection scope: two documents imported
//! from one folder would overwrite each other's. Only a document that names no
//! host gets a `{{baseUrl}}` reference to fill in.
//!
//! ponytail: a `$ref` is followed inside the document only. A specification
//! split over several files loses the parts it keeps elsewhere; bundling it
//! first (`redocly bundle`) is the way round until that is worth building.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    Import, container, cookie_header, double_braces, first_of, form_body, keep_media_type, list,
    request, scalar, text, text_body,
};
use crate::models::auth::{ApiKeyLocation, AuthDraft, AuthType};
use crate::models::body::{BodyDraft, BodyType};
use crate::models::collection::{Node, NodeKind};
use crate::models::key_value::{FieldKind, KeyValue};
use crate::models::method::HttpMethod;
use crate::models::snapshot::RequestSnapshot;

pub(super) fn import(document: &Value) -> Import {
    let name = document
        .pointer("/info/title")
        .and_then(Value::as_str)
        .unwrap_or("OpenAPI");

    let mut untagged = Vec::new();
    let mut tagged: BTreeMap<&str, Vec<Node>> = BTreeMap::new();
    let paths = document.get("paths").and_then(Value::as_object);
    for (path, item) in paths.into_iter().flatten() {
        let item = resolve(item, document);
        for (verb, operation) in item.as_object().into_iter().flatten() {
            let Some(method) = HttpMethod::parse(verb) else {
                continue;
            };
            let node = endpoint(document, path, item, method, operation);
            match list(operation, "tags").first().and_then(Value::as_str) {
                Some(tag) => tagged.entry(tag).or_default().push(node),
                None => untagged.push(node),
            }
        }
    }

    let mut children: Vec<Node> = tagged
        .into_iter()
        .map(|(tag, requests)| container(NodeKind::Folder, tag, requests))
        .collect();
    children.append(&mut untagged);

    Import {
        roots: vec![container(NodeKind::Collection, name, children)],
        ..Import::default()
    }
}

fn endpoint(
    document: &Value,
    path: &str,
    item: &Value,
    method: HttpMethod,
    operation: &Value,
) -> Node {
    let fallback = format!("{} {path}", method.as_str());
    let name = first_of(
        &[text(operation, "summary"), text(operation, "operationId")],
        &fallback,
    );

    // An operation's parameter replaces the path's one of the same name and
    // place.
    let mut parameters: Vec<&Value> = Vec::new();
    for parameter in list(item, "parameters")
        .iter()
        .chain(list(operation, "parameters"))
    {
        let parameter = resolve(parameter, document);
        let same = |held: &&Value| {
            text(held, "name") == text(parameter, "name")
                && text(held, "in") == text(parameter, "in")
        };
        parameters.retain(|held| !same(held));
        parameters.push(parameter);
    }
    let rows = |place: &str| -> Vec<KeyValue> {
        parameters
            .iter()
            .filter(|parameter| text(parameter, "in") == place)
            .map(|parameter| row(parameter, document))
            .collect()
    };

    let mut headers = rows("header");
    headers.extend(cookie_header(&rows("cookie")));
    let body = match operation.get("requestBody") {
        Some(body) => content_body(resolve(body, document), document, &mut headers),
        None => swagger_body(document, operation, &parameters, &mut headers),
    };

    let server = base_url(document, item, operation);
    request(
        name,
        RequestSnapshot {
            method,
            url: format!("{server}/{}", double_braces(path).trim_start_matches('/')),
            params: rows("query"),
            headers,
            body,
            auth: auth(document, operation),
            ..RequestSnapshot::default()
        },
    )
}

/// Where an operation is served, without a trailing slash.
fn base_url(document: &Value, item: &Value, operation: &Value) -> String {
    let server = [operation, item, document]
        .into_iter()
        .find_map(|holder| list(holder, "servers").first());

    let url = match server {
        Some(server) => {
            let mut url = text(server, "url").to_string();
            let variables = server.get("variables").and_then(Value::as_object);
            for (name, variable) in variables.into_iter().flatten() {
                if let Some(default) = variable.get("default") {
                    url = url.replace(&format!("{{{name}}}"), &scalar(default));
                }
            }
            double_braces(&url)
        }
        None => {
            let base = text(document, "basePath");
            let schemes = list(document, "schemes");
            let scheme = match schemes.first().and_then(Value::as_str) {
                Some(first) if !schemes.iter().any(|scheme| scheme == "https") => first,
                _ => "https",
            };
            match text(document, "host") {
                "" => base.to_string(),
                host => format!("{scheme}://{host}{base}"),
            }
        }
    };

    let url = url.trim_end_matches('/');
    if url.contains("://") || url.starts_with("{{") {
        url.to_string()
    } else if url.is_empty() {
        "{{baseUrl}}".to_string()
    } else {
        format!("{{{{baseUrl}}}}/{}", url.trim_start_matches('/'))
    }
}

/// A parameter with the value the document suggests for it. Optional ones are
/// left switched off: offered, not sent.
fn row(parameter: &Value, document: &Value) -> KeyValue {
    let schema = parameter
        .get("schema")
        .map_or(parameter, |schema| resolve(schema, document));
    let value = example_of(parameter, document)
        .or_else(|| suggested(schema))
        .unwrap_or_default();
    KeyValue {
        enabled: parameter.get("required").and_then(Value::as_bool) == Some(true),
        ..KeyValue::text(text(parameter, "name"), cell(&value))
    }
}

/// The value a schema itself puts forward, if any.
fn suggested(schema: &Value) -> Option<Value> {
    ["example", "default", "const"]
        .into_iter()
        .find_map(|key| schema.get(key))
        .or_else(|| list(schema, "examples").first())
        .or_else(|| list(schema, "enum").first())
        .cloned()
}

/// The example written beside a schema, on a parameter or a media type.
fn example_of(holder: &Value, document: &Value) -> Option<Value> {
    if let Some(example) = holder.get("example") {
        return Some(example.clone());
    }
    let named = holder.get("examples")?.as_object()?.values().next()?;
    resolve(named, document).get("value").cloned()
}

/// A list as the comma-separated text a query string carries.
fn cell(value: &Value) -> String {
    match value {
        Value::Array(items) => items.iter().map(scalar).collect::<Vec<_>>().join(","),
        other => scalar(other),
    }
}

/// An OpenAPI 3 `requestBody`.
fn content_body(body: &Value, document: &Value, headers: &mut Vec<KeyValue>) -> BodyDraft {
    let Some(content) = body.get("content").and_then(Value::as_object) else {
        return BodyDraft::default();
    };
    let Some((media, described)) = content
        .iter()
        .find(|(media, _)| media.contains("json"))
        .or_else(|| content.iter().next())
    else {
        return BodyDraft::default();
    };
    let schema = described.get("schema").unwrap_or(&Value::Null);
    described_body(
        media,
        example_of(described, document),
        schema,
        document,
        headers,
    )
}

/// Swagger 2 has no `requestBody`: a body is a parameter, or several.
fn swagger_body(
    document: &Value,
    operation: &Value,
    parameters: &[&Value],
    headers: &mut Vec<KeyValue>,
) -> BodyDraft {
    let consumes = [operation, document]
        .into_iter()
        .find_map(|holder| list(holder, "consumes").first()?.as_str());

    let fields: Vec<&&Value> = parameters
        .iter()
        .filter(|parameter| text(parameter, "in") == "formData")
        .collect();
    if !fields.is_empty() {
        let is_file = |field: &Value| text(field, "type") == "file";
        let multipart =
            consumes == Some("multipart/form-data") || fields.iter().any(|field| is_file(field));
        let rows = fields
            .iter()
            .map(|field| KeyValue {
                kind: if is_file(field) {
                    FieldKind::File
                } else {
                    FieldKind::Text
                },
                ..row(field, document)
            })
            .collect();
        return form_body(
            if multipart {
                BodyType::FormData
            } else {
                BodyType::UrlEncoded
            },
            rows,
        );
    }

    match parameters
        .iter()
        .find(|parameter| text(parameter, "in") == "body")
    {
        Some(body) => described_body(
            consumes.unwrap_or("application/json"),
            example_of(body, document),
            body.get("schema").unwrap_or(&Value::Null),
            document,
            headers,
        ),
        None => BodyDraft::default(),
    }
}

fn described_body(
    media: &str,
    example: Option<Value>,
    schema: &Value,
    document: &Value,
    headers: &mut Vec<KeyValue>,
) -> BodyDraft {
    let form = match media {
        "multipart/form-data" => Some(BodyType::FormData),
        "application/x-www-form-urlencoded" => Some(BodyType::UrlEncoded),
        _ => None,
    };
    if let Some(kind) = form {
        return form_body(kind, fields(example, schema, document));
    }
    if media == "application/octet-stream" {
        return form_body(BodyType::Binary, Vec::new());
    }

    let written = match example {
        Some(Value::String(text)) => text,
        Some(example) => format!("{example:#}"),
        None if media.contains("json") => format!("{:#}", sample(schema, document)),
        // A JSON sample would be the wrong language here, so nothing is better.
        None => String::new(),
    };
    let draft = text_body(media, written);
    keep_media_type(media, &draft, headers);
    draft
}

/// A form's rows: one per property of its schema.
fn fields(example: Option<Value>, schema: &Value, document: &Value) -> Vec<KeyValue> {
    let schema = resolve(schema, document);
    let values = example.unwrap_or_else(|| sample(schema, document));
    let properties = schema.get("properties").and_then(Value::as_object);
    properties
        .into_iter()
        .flatten()
        .map(|(name, property)| {
            let property = resolve(property, document);
            if text(property, "format") == "binary" {
                return KeyValue::file(name, "");
            }
            KeyValue::text(name, values.get(name).map(cell).unwrap_or_default())
        })
        .collect()
}

/// The first scheme the operation accepts. The document never holds a
/// credential, so what arrives is the right scheme with its fields empty.
fn auth(document: &Value, operation: &Value) -> AuthDraft {
    let Some(name) = [operation, document]
        .into_iter()
        .find_map(|holder| holder.get("security"))
        .and_then(|security| security.get(0)?.as_object()?.keys().next())
    else {
        return AuthDraft::default();
    };
    let Some(scheme) = [
        document.pointer("/components/securitySchemes"),
        document.get("securityDefinitions"),
    ]
    .into_iter()
    .flatten()
    .find_map(|schemes| schemes.get(name)) else {
        return AuthDraft::default();
    };
    let scheme = resolve(scheme, document);

    let kind = match text(scheme, "type") {
        "basic" => AuthType::Basic,
        "http" if text(scheme, "scheme").eq_ignore_ascii_case("basic") => AuthType::Basic,
        "http" if text(scheme, "scheme").eq_ignore_ascii_case("bearer") => AuthType::Bearer,
        "oauth2" | "openIdConnect" => AuthType::Bearer,
        "apiKey" if text(scheme, "in") != "cookie" => AuthType::ApiKey,
        _ => AuthType::None,
    };
    AuthDraft {
        kind,
        key_name: text(scheme, "name").to_string(),
        key_location: if text(scheme, "in") == "query" {
            ApiKeyLocation::Query
        } else {
            ApiKeyLocation::Header
        },
        ..AuthDraft::default()
    }
}

/// Follows `$ref`s within `document`. One that leads out of it, nowhere, or in
/// a circle resolves to null.
fn resolve<'a>(value: &'a Value, document: &'a Value) -> &'a Value {
    let mut value = value;
    for _ in 0..16 {
        let Some(target) = value.get("$ref").and_then(Value::as_str) else {
            return value;
        };
        value = target
            .strip_prefix('#')
            .and_then(|pointer| document.pointer(pointer))
            .unwrap_or(&Value::Null);
    }
    &Value::Null
}

/// How many levels a made-up body goes down. A schema may refer to itself.
const SAMPLE_DEPTH: usize = 8;
/// How many values one made-up body may hold: depth alone does not bound a
/// wide schema that refers to itself.
const SAMPLE_VALUES: usize = 2_000;

/// A document that fits `schema`: its own examples and defaults where it has
/// them, a zero of the right type where it does not.
pub(super) fn sample(schema: &Value, document: &Value) -> Value {
    let mut budget = SAMPLE_VALUES;
    sample_within(schema, document, SAMPLE_DEPTH, &mut budget)
}

fn sample_within(schema: &Value, document: &Value, depth: usize, budget: &mut usize) -> Value {
    if depth == 0 || *budget == 0 {
        return Value::Null;
    }
    *budget -= 1;
    let schema = resolve(schema, document);
    if let Some(value) = suggested(schema) {
        return value;
    }

    let parts = list(schema, "allOf");
    if !parts.is_empty() {
        let mut merged = object(schema, document, depth, budget);
        for part in parts {
            if let Value::Object(part) = sample_within(part, document, depth - 1, budget) {
                merged.extend(part);
            }
        }
        return Value::Object(merged);
    }
    if let Some(choice) = ["oneOf", "anyOf"]
        .into_iter()
        .find_map(|key| list(schema, key).first())
    {
        return sample_within(choice, document, depth - 1, budget);
    }

    // OpenAPI 3.1 writes a nullable type as `["string", "null"]`.
    let kind = match schema.get("type") {
        Some(Value::Array(kinds)) => kinds
            .iter()
            .filter_map(Value::as_str)
            .find(|kind| *kind != "null")
            .unwrap_or_default(),
        _ => text(schema, "type"),
    };
    match kind {
        "string" => "string".into(),
        "integer" | "number" => 0.into(),
        "boolean" => false.into(),
        "array" => {
            let items = schema.get("items").unwrap_or(&Value::Null);
            Value::Array(vec![sample_within(items, document, depth - 1, budget)])
        }
        _ if kind == "object" || schema.get("properties").is_some() => {
            Value::Object(object(schema, document, depth, budget))
        }
        _ => Value::Null,
    }
}

fn object(
    schema: &Value,
    document: &Value,
    depth: usize,
    budget: &mut usize,
) -> Map<String, Value> {
    let properties = schema.get("properties").and_then(Value::as_object);
    properties
        .into_iter()
        .flatten()
        .filter(|(_, property)| property.get("readOnly") != Some(&Value::Bool(true)))
        .map(|(name, property)| {
            let value = sample_within(property, document, depth - 1, budget);
            (name.clone(), value)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::parse_import;
    use super::{SAMPLE_VALUES, sample};
    use crate::models::auth::AuthType;
    use crate::models::body::BodyType;
    use crate::models::key_value::FieldKind;
    use crate::models::method::HttpMethod;

    const YAML: &str = r##"
openapi: 3.0.3
info: {title: Pets, version: "1"}
servers:
  - url: https://{region}.example.com/v1/
    variables: {region: {default: eu}}
security: [{token: []}]
paths:
  /pets/{petId}:
    parameters:
      - {name: petId, in: path, required: true, schema: {type: string}}
    post:
      tags: [pets]
      summary: Update a pet
      parameters:
        - {name: dryRun, in: query, schema: {type: boolean, default: true}}
        - {name: X-Trace, in: header, required: true, example: abc}
      requestBody:
        content:
          application/json:
            schema: {$ref: "#/components/schemas/Pet"}
      responses:
        200: {description: ok}
  /upload:
    post:
      security: []
      requestBody:
        content:
          multipart/form-data:
            schema:
              type: object
              properties:
                photo: {type: string, format: binary}
                caption: {type: string, example: Rex}
      responses: {}
components:
  securitySchemes:
    token: {type: http, scheme: bearer}
  schemas:
    Pet:
      type: object
      properties:
        id: {type: integer, readOnly: true}
        name: {type: string, example: Rex}
        parent: {$ref: "#/components/schemas/Pet"}
"##;

    #[test]
    fn an_openapi_3_yaml_document_imports() {
        let imported = parse_import(YAML.as_bytes()).expect("imports");
        let pets = &imported.roots[0];
        assert_eq!(pets.name, "Pets");
        assert_eq!(pets.children[0].name, "pets");

        let update = &pets.children[0].children[0];
        assert_eq!(update.name, "Update a pet");
        let update = update.snapshot().expect("request");
        assert_eq!(update.method, HttpMethod::Post);
        assert_eq!(update.url, "https://eu.example.com/v1/pets/{{petId}}");
        assert_eq!(update.auth.kind, AuthType::Bearer);
        assert_eq!(update.params[0].value, "true");
        assert!(!update.params[0].enabled, "an optional parameter was sent");
        assert!(update.headers[0].enabled);
        let body: serde_json::Value = serde_json::from_str(&update.body.text).expect("JSON");
        assert_eq!(body["name"], "Rex");
        assert!(body.get("id").is_none(), "a read-only field was sent");

        let upload = pets.children[1].snapshot().expect("request");
        assert_eq!(upload.auth.kind, AuthType::None);
        assert_eq!(upload.body.kind, BodyType::FormData);
        let photo = upload.body.fields.iter().find(|row| row.key == "photo");
        assert_eq!(photo.expect("a photo row").kind, FieldKind::File);
    }

    #[test]
    fn a_swagger_2_document_imports() {
        let json = json!({
            "swagger": "2.0", "info": {"title": "Old"},
            "host": "api.example.com", "basePath": "/v2", "schemes": ["http"],
            "securityDefinitions": {"key": {"type": "apiKey", "name": "X-Key", "in": "header"}},
            "paths": {
                "/a": {"put": {"security": [{"key": []}], "parameters": [
                    {"name": "body", "in": "body", "schema": {"type": "array", "items": {"type": "integer"}}}]}},
                "/b": {"post": {"parameters": [
                    {"name": "q", "in": "formData", "type": "string", "required": true, "default": "x"}]}}
            }
        });
        let imported = parse_import(json.to_string().as_bytes()).expect("imports");
        let put = imported.roots[0].children[0].snapshot().expect("request");
        assert_eq!(put.url, "http://api.example.com/v2/a");
        assert_eq!(put.auth.key_name, "X-Key");
        assert_eq!(put.body.kind, BodyType::Json);
        let post = imported.roots[0].children[1].snapshot().expect("request");
        assert_eq!(post.body.kind, BodyType::UrlEncoded);
        assert_eq!(post.body.fields[0].value, "x");
    }

    #[test]
    fn a_document_naming_no_host_asks_for_one() {
        let json =
            br#"{"openapi": "3.1.0", "servers": [{"url": "/api"}], "paths": {"/a": {"get": {}}}}"#;
        let imported = parse_import(json).expect("imports");
        let get = imported.roots[0].children[0].snapshot().expect("request");
        assert_eq!(get.url, "{{baseUrl}}/api/a");
    }

    #[test]
    fn a_wide_schema_that_refers_to_itself_stays_bounded() {
        let properties: serde_json::Map<_, _> = (0..30)
            .map(|n| (format!("p{n}"), json!({"$ref": "#/node"})))
            .collect();
        let document = json!({"node": {"type": "object", "properties": properties}});
        let made = sample(&json!({"$ref": "#/node"}), &document).to_string();
        // Every value is at most `"p00":null,` or one pair of braces; 30 null
        // siblings hang off each object the budget paid for.
        assert!(made.len() < SAMPLE_VALUES * 30 * 12);
    }
}
