use std::path::PathBuf;

use super::{ImportError, double_braces, fill_segments, import_paths, parse_import};
use crate::models::key_value::KeyValue;

/// A folder under the system's temporary one, removed when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("dodo-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary folder");
        Self(path)
    }

    fn write(&self, file: &str, contents: &str) -> &Self {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a subfolder");
        std::fs::write(path, contents).expect("a written file");
        self
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn postman(name: &str, base: &str) -> String {
    format!(
        r#"{{"info": {{"name": "{name}"}},
            "item": [{{"name": "One", "request": {{"method": "GET", "url": "{{{{baseUrl}}}}/a"}}}}],
            "variable": [{{"key": "baseUrl", "value": "{base}"}}]}}"#
    )
}

#[test]
fn a_folder_imports_every_collection_in_it_and_names_the_rest() {
    let folder = Folder::new("mixed");
    folder
        .write("a.postman_collection.json", &postman("A", "https://a"))
        .write("nested/b.json", &postman("B", "https://b"))
        .write(
            "nested/api.yaml",
            "openapi: 3.0.0\npaths: {/x: {get: {summary: X}}}",
        )
        .write(
            "env.json",
            r#"{"name": "Dev", "values": [{"key": "k", "value": "v"}]}"#,
        )
        .write("package.json", r#"{"name": "not-a-collection"}"#)
        .write("broken.json", "{")
        .write("readme.md", "ignored")
        .write(".hidden/c.json", &postman("Hidden", "x"))
        .write("node_modules/d.json", &postman("Dependency", "x"))
        .write(
            "bruno/bruno.json",
            r#"{"version": "1", "name": "Bru", "type": "collection"}"#,
        )
        .write(
            "bruno/collection.bru",
            "auth {\n  mode: bearer\n}\n\nauth:bearer {\n  token: t\n}\n",
        )
        .write(
            "bruno/users/second.bru",
            "meta {\n  seq: 2\n}\n\nget {\n  url: https://x/2\n}\n",
        )
        .write(
            "bruno/users/z-first.bru",
            "meta {\n  name: First\n  seq: 1\n}\n\nget {\n  url: https://x/1\n  auth: inherit\n}\n",
        )
        .write("bruno/environments/Local.bru", "vars {\n  host: x\n}\n");

    let report = import_paths(std::slice::from_ref(&folder.0)).expect("imports");

    let names: Vec<_> = report.import.roots.iter().map(|it| &*it.name).collect();
    assert_eq!(names, ["A", "Bru", "OpenAPI", "B"]);
    assert_eq!(report.requests, 5);
    assert_eq!(report.files, 5);
    assert_eq!(report.skipped, ["broken.json", "package.json"]);

    let users = &report.import.roots[1].children[0];
    assert_eq!(users.children[0].name, "First");
    assert_eq!(users.children[1].name, "second");
    let first = users.children[0].snapshot().expect("request");
    assert_eq!(first.auth.token, "t");

    let environments: Vec<_> = report
        .import
        .environments
        .iter()
        .map(|it| &*it.name)
        .collect();
    assert_eq!(environments, ["Bru / Local", "Dev"]);

    // Two collections, two hosts, one scope: the first stands and the clash is
    // said out loud, because B's requests now go to A's server.
    assert_eq!(report.import.variables[0].value, "https://a");
    assert_eq!(report.conflicts, ["baseUrl"]);
    assert_eq!(report.notices().len(), 4);
}

#[test]
fn a_folder_with_nothing_in_it_says_so() {
    let folder = Folder::new("empty");
    folder.write("package.json", "{}");
    assert!(matches!(
        import_paths(std::slice::from_ref(&folder.0)),
        Err(ImportError::NothingFound)
    ));
}

#[test]
fn one_bad_file_among_several_does_not_cost_the_others() {
    let folder = Folder::new("several");
    folder
        .write("good.json", &postman("Good", "x"))
        .write("bad.json", "{");
    let paths = [folder.0.join("bad.json"), folder.0.join("good.json")];
    let report = import_paths(&paths).expect("imports");
    assert_eq!(report.import.roots.len(), 1);
    assert_eq!(report.skipped, ["bad.json"]);

    // Alone, it is the parser's own complaint that is worth reading.
    assert!(matches!(
        import_paths(&paths[..1]),
        Err(ImportError::Unreadable { .. })
    ));
}

#[cfg(unix)]
#[test]
fn a_folder_walk_does_not_follow_links() {
    let folder = Folder::new("links");
    folder.write("a.json", &postman("A", "x"));
    std::os::unix::fs::symlink(&folder.0, folder.0.join("loop")).expect("a link");
    let report = import_paths(std::slice::from_ref(&folder.0)).expect("imports");
    assert_eq!(report.files, 1);
}

#[test]
fn a_large_import_arrives_folded() {
    let items: Vec<_> = (0..60)
        .map(|n| format!(r#"{{"name": "{n}", "request": {{"method": "GET", "url": "x"}}}}"#))
        .collect();
    let folder = Folder::new("large");
    folder.write(
        "a.json",
        &format!(r#"{{"info": {{}}, "item": [{}]}}"#, items.join(",")),
    );
    let report = import_paths(std::slice::from_ref(&folder.0)).expect("imports");
    assert!(!report.import.roots[0].expanded);
}

#[test]
fn a_byte_order_mark_is_not_part_of_the_document() {
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    bytes.extend(postman("A", "x").bytes());
    assert!(parse_import(&bytes).is_ok());
}

#[test]
fn path_parameters_become_values_or_references() {
    let values = [KeyValue::text("id", "7"), KeyValue::text("blank", "")];
    assert_eq!(
        fill_segments("https://x:8080/a/:id/:blank/:other?t=:id", &values),
        "https://x:8080/a/7/{{blank}}/{{other}}?t=:id"
    );
    assert_eq!(double_braces("/{{v}}/pets/{id}"), "/{{v}}/pets/{{id}}");
}
