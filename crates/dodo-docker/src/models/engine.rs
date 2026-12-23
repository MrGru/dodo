//! Which engine the Docker tool is connected to, and its version: the tag at
//! the right of the toolbar and the lead of the status bar's Docker line.
//!
//! Podman and Kiri answer the same `/version` call as Docker, so the only way to
//! tell them apart is what the response *names*: Podman reports a "Podman
//! Engine" component, Kiri a "Kiri" one (and platform), Docker an "Engine" one
//! beside a "Docker Engine - …" platform. The rule is pure so it is tested
//! without a daemon; the service hands it the names.

use crate::i18n::{Str, docker};

/// The engines this tool tells apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EngineKind {
    Docker,
    Podman,
    Kiri,
}

impl EngineKind {
    /// The product name. A term, identical in every language.
    pub fn name(self) -> Str {
        match self {
            EngineKind::Docker => docker::Text::Docker.into(),
            EngineKind::Podman => docker::Text::Podman.into(),
            EngineKind::Kiri => docker::Text::Kiri.into(),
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
    /// Reads the engine off what a `/version` response carries — the platform
    /// name and every component, each as `(name, version)`. Any name mentioning
    /// Podman makes it Podman, a name that is exactly Kiri makes it Kiri, and
    /// anything else is Docker, which is what every other Docker-API engine
    /// presents itself as.
    ///
    /// `version` is the response's own, except for Kiri, where that is the
    /// Docker version it emulates and the Kiri component carries Kiri's. An
    /// absent version is an empty string rather than a failure: the tag then
    /// shows the engine alone.
    pub fn from_names<'a>(
        names: impl IntoIterator<Item = (&'a str, &'a str)>,
        version: Option<&'a str>,
    ) -> Self {
        let mut kind = EngineKind::Docker;
        let mut kiri_version = "";
        for (name, component_version) in names {
            if name.to_ascii_lowercase().contains("podman") {
                kind = EngineKind::Podman;
            } else if name.eq_ignore_ascii_case("kiri") {
                kind = EngineKind::Kiri;
                if !component_version.is_empty() {
                    kiri_version = component_version;
                }
            }
        }
        let version = match kind {
            EngineKind::Kiri => kiri_version,
            _ => version.unwrap_or_default(),
        };
        Self {
            kind,
            version: version.trim().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EngineInfo, EngineKind};

    #[test]
    fn a_podman_component_makes_it_podman() {
        let info = EngineInfo::from_names(
            [("linux/arm64", ""), ("Podman Engine", "5.2.1")],
            Some("5.2.1"),
        );
        assert_eq!(info.kind, EngineKind::Podman);
        assert_eq!(info.version, "5.2.1");
    }

    /// Kiri 0.3.4's real names: its `version` is the Docker one it emulates.
    #[test]
    fn kiri_is_labelled_with_its_own_version() {
        let info = EngineInfo::from_names(
            [("Kiri", ""), ("Engine", "28.0.0"), ("Kiri", "0.3.4")],
            Some("28.0.0"),
        );
        assert_eq!(info.kind, EngineKind::Kiri);
        assert_eq!(info.version, "0.3.4");
        assert_eq!(
            EngineInfo::from_names([("Kiri", "")], Some("28.0.0")).version,
            ""
        );
    }

    #[test]
    fn anything_else_is_docker() {
        let info = EngineInfo::from_names(
            [
                ("Docker Engine - Community", ""),
                ("Engine", "27.3.1"),
                ("containerd", "1.7.0"),
            ],
            Some(" 27.3.1 "),
        );
        assert_eq!(info.kind, EngineKind::Docker);
        assert_eq!(info.version, "27.3.1");
        assert_eq!(EngineInfo::from_names([], None).version, "");
    }
}
