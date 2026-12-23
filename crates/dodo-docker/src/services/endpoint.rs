//! Which endpoint the Docker CLI would talk to: `DOCKER_HOST`, then the
//! context named by `DOCKER_CONTEXT`, then the `currentContext` of the CLI's
//! `config.json`. Without this a runtime reached only through its context (Kiri,
//! Colima, OrbStack) shows as running while every list stays unreachable.
//!
//! Read straight off disk, never by shelling out to `docker`, which may not be
//! on the `PATH` of an app launched from Finder. Everything that cannot be used
//! — the `default` context, a missing or malformed file, a transport dodo has no
//! client for, a socket that is not there — answers `None`, and
//! [`engine`](super::engine) carries on with its own probes.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::paths::HostOs;

/// The host the environment or the current context selects, if dodo can use it.
pub fn selected_host() -> Option<String> {
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let os = crate::paths::current();
    let home = var(if os == HostOs::Windows {
        "USERPROFILE"
    } else {
        "HOME"
    });
    let config_dir = var("DOCKER_CONFIG")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| Path::new(&home).join(".docker")));
    resolve(
        var("DOCKER_HOST"),
        var("DOCKER_CONTEXT"),
        config_dir.as_deref(),
        os,
    )
}

fn resolve(
    docker_host: Option<String>,
    docker_context: Option<String>,
    config_dir: Option<&Path>,
    os: HostOs,
) -> Option<String> {
    // Taken as written: the user asked for this host by name, so a bad one is an
    // error to show rather than a reason to connect somewhere else.
    if docker_host.is_some() {
        return docker_host;
    }
    let config_dir = config_dir?;
    let name = match docker_context {
        Some(name) => name,
        None => read_json(&config_dir.join("config.json"))?
            .get("currentContext")?
            .as_str()?
            .to_string(),
    };
    if name.is_empty() || name == "default" {
        return None;
    }
    context_host(config_dir, &name, os)
}

/// The Docker endpoint of the context called `name`, found by the `Name` inside
/// each `contexts/meta/*/meta.json`.
fn context_host(config_dir: &Path, name: &str, os: HostOs) -> Option<String> {
    let contexts = config_dir.join("contexts");
    let entry = std::fs::read_dir(contexts.join("meta"))
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let meta = read_json(&entry.path().join("meta.json"))?;
            (meta.get("Name")?.as_str()? == name).then_some((entry.file_name(), meta))
        });
    let (directory, meta) = entry?;
    let endpoint = meta.get("Endpoints")?.get("docker")?;
    let host = endpoint.get("Host")?.as_str()?;

    let usable = if let Some(socket) = host.strip_prefix("unix://") {
        os != HostOs::Windows && Path::new(socket).exists()
    } else if host.starts_with("npipe://") {
        os == HostOs::Windows
    } else if host.starts_with("tcp://") || host.starts_with("http://") {
        // dodo's client is built without TLS, so a context that needs it is one
        // it cannot use.
        let skips_verify = endpoint.get("SkipTLSVerify").and_then(Value::as_bool);
        skips_verify != Some(true) && !contexts.join("tls").join(directory).exists()
    } else {
        false
    };
    usable.then(|| host.to_string())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::resolve;
    use crate::paths::HostOs;

    /// A throwaway Docker config directory, removed on drop.
    struct ConfigDir(PathBuf);

    impl ConfigDir {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "dodo-docker-endpoint-{}-{test}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, relative: &str, content: &str) {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }

        fn current(&self, name: &str) {
            self.write("config.json", &format!(r#"{{"currentContext":"{name}"}}"#));
        }

        /// A context in the shape `docker context create` writes.
        fn context(&self, directory: &str, name: &str, host: &str) {
            let host = serde_json::to_string(host).unwrap();
            self.write(
                &format!("contexts/meta/{directory}/meta.json"),
                &format!(
                    r#"{{"Name":"{name}","Metadata":{{"Description":"x"}},"Endpoints":{{"docker":{{"Host":{host},"SkipTLSVerify":false}}}}}}"#
                ),
            );
        }

        /// A file standing in for a socket: only its existence is asked about.
        fn socket(&self, name: &str) -> String {
            self.write(name, "");
            format!("unix://{}", self.0.join(name).display())
        }

        fn resolve(&self, host: Option<&str>, context: Option<&str>) -> Option<String> {
            resolve(
                host.map(str::to_string),
                context.map(str::to_string),
                Some(&self.0),
                HostOs::MacOs,
            )
        }
    }

    impl Drop for ConfigDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn docker_host_beats_docker_context_beats_the_current_context() {
        let config = ConfigDir::new("order");
        let current = config.socket("current.sock");
        let named = config.socket("named.sock");
        config.context("aaa", "kiri", &current);
        config.context("bbb", "other", &named);
        config.current("kiri");

        assert_eq!(config.resolve(None, None), Some(current));
        assert_eq!(config.resolve(None, Some("other")), Some(named));
        assert_eq!(
            config.resolve(Some("tcp://example:2375"), Some("other")),
            Some("tcp://example:2375".to_string())
        );
    }

    #[test]
    fn the_default_context_falls_through_even_when_named_by_the_environment() {
        let config = ConfigDir::new("default");
        config.context("aaa", "kiri", &config.socket("kiri.sock"));
        config.current("default");
        assert_eq!(config.resolve(None, None), None);
        config.current("kiri");
        assert_eq!(config.resolve(None, Some("default")), None);
    }

    #[test]
    fn a_missing_or_malformed_file_falls_through() {
        let config = ConfigDir::new("broken");
        assert_eq!(config.resolve(None, None), None, "no config.json");
        config.write("config.json", "not json");
        assert_eq!(config.resolve(None, None), None, "malformed config.json");
        config.write("config.json", r#"{"auths":{}}"#);
        assert_eq!(config.resolve(None, None), None, "no currentContext");
        config.current("kiri");
        assert_eq!(config.resolve(None, None), None, "no contexts");
        config.write("contexts/meta/aaa/meta.json", "{");
        assert_eq!(config.resolve(None, None), None, "malformed meta.json");
        config.write("contexts/meta/bbb/meta.json", r#"{"Name":"kiri"}"#);
        assert_eq!(config.resolve(None, None), None, "no endpoint");
        assert_eq!(resolve(None, None, None, HostOs::MacOs), None, "no home");
    }

    #[test]
    fn a_broken_neighbour_does_not_hide_the_named_context() {
        let config = ConfigDir::new("neighbour");
        config.write("contexts/meta/aaa/meta.json", "{");
        let socket = config.socket("kiri.sock");
        config.context("bbb", "kiri", &socket);
        config.current("kiri");
        assert_eq!(config.resolve(None, None), Some(socket));
    }

    #[test]
    fn a_context_whose_socket_is_absent_does_not_block_the_probes() {
        let config = ConfigDir::new("absent");
        config.context("aaa", "kiri", "unix:///nonexistent/dodo/docker.sock");
        config.current("kiri");
        assert_eq!(config.resolve(None, None), None);
    }

    #[test]
    fn only_transports_dodo_has_a_client_for_are_taken() {
        let config = ConfigDir::new("transports");
        config.current("c");
        for host in ["ssh://user@example", "https://example:2376", "fd://"] {
            config.context("aaa", "c", host);
            assert_eq!(config.resolve(None, None), None, "{host}");
        }

        let pipe = "npipe:////./pipe/kiri";
        config.context("aaa", "c", pipe);
        assert_eq!(config.resolve(None, None), None, "a pipe off Windows");
        assert_eq!(
            resolve(None, None, Some(Path::new(&config.0)), HostOs::Windows),
            Some(pipe.to_string())
        );

        config.context("aaa", "c", "tcp://example:2375");
        assert_eq!(
            config.resolve(None, None),
            Some("tcp://example:2375".to_string())
        );
        config.write("contexts/tls/aaa/docker/ca.pem", "");
        assert_eq!(config.resolve(None, None), None, "TLS material");
    }
}
