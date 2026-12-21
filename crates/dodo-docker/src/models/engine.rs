//! Which engine the Docker tool is connected to, and its version: the tag at
//! the right of the toolbar and the lead of the status bar's Docker line.
//!
//! Podman's Docker-compatible socket answers the same `/version` call as Docker,
//! so the only way to tell them apart is what the response *names*: Podman
//! reports a "Podman Engine" component, Docker an "Engine" one beside a
//! "Docker Engine - …" platform. The rule is pure so it is tested without a
//! daemon; the service hands it the names.

use crate::i18n::{Str, docker};

/// The two engines this tool speaks to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EngineKind {
    Docker,
    Podman,
}

impl EngineKind {
    /// The product name. A term, identical in every language.
    pub fn name(self) -> Str {
        match self {
            EngineKind::Docker => docker::Text::Docker.into(),
            EngineKind::Podman => docker::Text::Podman.into(),
        }
    }
}

/// The connected engine and the version it reports.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EngineInfo {
    pub kind: EngineKind,
    pub version: String,
}

impl EngineInfo {
    /// Reads the engine off the names a `/version` response carries — the
    /// platform name and every component name. Any of them mentioning Podman
    /// makes it Podman; anything else is Docker, which is what every other
    /// Docker-API engine presents itself as. An absent version is an empty
    /// string rather than a failure: the tag then shows the engine alone.
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>, version: Option<&str>) -> Self {
        let podman = names
            .into_iter()
            .any(|name| name.to_ascii_lowercase().contains("podman"));
        Self {
            kind: if podman {
                EngineKind::Podman
            } else {
                EngineKind::Docker
            },
            version: version.unwrap_or_default().trim().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineInfo, EngineKind};

    #[test]
    fn a_podman_component_makes_it_podman() {
        let info = EngineInfo::from_names(["linux/arm64", "Podman Engine"], Some("5.2.1"));
        assert_eq!(info.kind, EngineKind::Podman);
        assert_eq!(info.version, "5.2.1");
    }

    #[test]
    fn anything_else_is_docker() {
        let info = EngineInfo::from_names(
            ["Docker Engine - Community", "Engine", "containerd", "runc"],
            Some(" 27.3.1 "),
        );
        assert_eq!(info.kind, EngineKind::Docker);
        assert_eq!(info.version, "27.3.1");
        assert_eq!(EngineInfo::from_names([], None).version, "");
    }
}
