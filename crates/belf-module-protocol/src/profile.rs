//! Shared execution descriptors. Deployment approval is a host responsibility.
//!
//! A profile says what a module ships and how a host talks to it. It never
//! names deployment resources: container images are built by BELF CI from the
//! reviewed package, and a web extension's isolated origin is assigned by the
//! host.
use std::collections::BTreeMap;

use crate::is_canonical_module_id;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExecutionProfileKind {
    /// A process on the employee's computer, started by BELF Client.
    NativeSidecar,
    /// A JavaScript or WebAssembly bundle that the server runs in an isolate:
    /// Cloudflare Workers for Platforms in SaaS and `workerd` when self-hosted.
    Worker,
    /// A container built by BELF CI from the package's Dockerfile. Reserved
    /// for modules that a worker cannot serve.
    SaasService,
    /// UI loaded in a sandboxed iframe on a host-assigned isolated origin.
    WebExtension,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExecutionTransport {
    Stdio,
    NamedPipe,
    UnixSocket,
    Https,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServiceLifecycle {
    ChildProcess,
    SystemService,
}

/// Platforms a native sidecar can ship separate executables for, named as
/// .NET runtime identifiers like the BELF Client builds.
pub const NATIVE_PLATFORMS: &[&str] = &[
    "linux-arm64",
    "linux-x64",
    "osx-arm64",
    "osx-x64",
    "win-arm64",
    "win-x64",
];

/// The runtime identifier of the platform this code was compiled for, if it
/// is one of [`NATIVE_PLATFORMS`].
pub fn current_platform() -> Option<&'static str> {
    let os = match std::env::consts::OS {
        "windows" => "win",
        "macos" => "osx",
        "linux" => "linux",
        _ => return None,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    let platform = format!("{os}-{arch}");
    NATIVE_PLATFORMS
        .iter()
        .copied()
        .find(|known| *known == platform)
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutionProfile {
    pub id: String,
    pub kind: ExecutionProfileKind,
    pub language: String,
    /// The file the host runs. A native sidecar declares either this or
    /// `platforms`.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub entrypoint: Option<String>,
    /// Native executables by platform, for languages that compile per OS and
    /// architecture.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub platforms: BTreeMap<String, String>,
    pub transport: ExecutionTransport,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub lifecycle: Option<ServiceLifecycle>,
    /// The package's Dockerfile that BELF CI builds a `saas-service` image from.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub dockerfile: Option<String>,
    /// Registry-only compatibility record of a legacy `runtime.kind`.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub legacy_runtime_kind: Option<String>,
}

// Missing fields use serde defaults. A present field must match its wire type,
// including when the host reads a registry without the manifest schema.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl ExecutionProfile {
    /// The entrypoint to start on `platform`: the platform's own executable,
    /// or the shared entrypoint.
    pub fn entrypoint_for(&self, platform: Option<&str>) -> Option<&str> {
        if self.platforms.is_empty() {
            self.entrypoint.as_deref()
        } else {
            platform.and_then(|platform| self.platforms.get(platform).map(String::as_str))
        }
    }

    /// Every packaged file the profile refers to.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.entrypoint
            .iter()
            .chain(self.platforms.values())
            .chain(self.dockerfile.iter())
            .map(String::as_str)
    }

    /// Checks the profile on its own. The owning module ID is accepted for
    /// checks that depend on it; none do since hosts assign web origins.
    pub fn validate(&self, _module_id: &str) -> Result<(), &'static str> {
        use ExecutionProfileKind::*;
        use ExecutionTransport::*;
        use ServiceLifecycle::*;
        if !is_canonical_module_id(&self.id) || self.language.trim().is_empty() {
            return Err("expected a canonical profile ID and a nonempty language");
        }
        if !self.files().all(module_relative) {
            return Err("profile paths must be module-relative");
        }
        let legacy = self.legacy_runtime_kind.as_deref();
        if legacy.is_some() && self.id != "legacy" {
            return Err("legacyRuntimeKind is reserved for the legacy profile");
        }
        if self.kind != NativeSidecar && !self.platforms.is_empty() {
            return Err("only native-sidecar profiles declare platforms");
        }
        if self.kind != SaasService && self.dockerfile.is_some() {
            return Err("only saas-service profiles declare a dockerfile");
        }
        if self.kind != NativeSidecar && (self.transport != Https || self.lifecycle.is_some()) {
            return Err("server and web profiles use HTTPS without a native lifecycle");
        }
        if self.kind != NativeSidecar && self.entrypoint.is_none() {
            return Err("profile requires an entrypoint");
        }
        match self.kind {
            NativeSidecar => {
                if legacy.is_some()
                    || !matches!(
                        (self.lifecycle, self.transport),
                        (Some(ChildProcess), Stdio) | (Some(SystemService), NamedPipe | UnixSocket)
                    )
                {
                    return Err(
                        "native-sidecar requires child-process/stdio or system-service/named-pipe or unix-socket",
                    );
                }
                if self.entrypoint.is_some() == !self.platforms.is_empty() {
                    return Err("native-sidecar declares exactly one of entrypoint and platforms");
                }
                if !self
                    .platforms
                    .keys()
                    .all(|platform| NATIVE_PLATFORMS.contains(&platform.as_str()))
                {
                    return Err(
                        "native platforms are linux-arm64, linux-x64, osx-arm64, osx-x64, win-arm64 or win-x64",
                    );
                }
            }
            Worker => match legacy {
                Some("node" | "wasm") => (),
                Some(_) => return Err("a legacy worker was declared as node or wasm"),
                None => {
                    let entrypoint = self.entrypoint.as_deref().unwrap_or_default();
                    if ![".js", ".mjs", ".wasm"]
                        .iter()
                        .any(|extension| entrypoint.ends_with(extension))
                    {
                        return Err("worker entrypoint must be a .js, .mjs or .wasm bundle");
                    }
                }
            },
            SaasService => match (legacy, &self.dockerfile) {
                (Some("remote"), None) | (None, Some(_)) => (),
                _ => return Err("saas-service requires the Dockerfile BELF CI builds"),
            },
            WebExtension => {
                if legacy.is_some() {
                    return Err("web-extension has no legacy runtime");
                }
            }
        }
        Ok(())
    }
}

fn module_relative(path: &str) -> bool {
    !path.split('/').any(|segment| {
        matches!(segment, "" | "." | "..")
            || segment.contains(['\\', ':'])
            || segment.chars().any(char::is_control)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(kind: ExecutionProfileKind) -> ExecutionProfile {
        ExecutionProfile {
            id: "api".into(),
            kind,
            language: "typescript".into(),
            entrypoint: Some("runtime/worker.js".into()),
            platforms: BTreeMap::new(),
            transport: ExecutionTransport::Https,
            lifecycle: None,
            dockerfile: None,
            legacy_runtime_kind: None,
        }
    }

    fn native() -> ExecutionProfile {
        ExecutionProfile {
            kind: ExecutionProfileKind::NativeSidecar,
            language: "rust".into(),
            entrypoint: None,
            platforms: BTreeMap::from([
                ("linux-x64".into(), "bin/linux-x64/calendar".into()),
                ("win-x64".into(), "bin/win-x64/calendar.exe".into()),
            ]),
            transport: ExecutionTransport::Stdio,
            lifecycle: Some(ServiceLifecycle::ChildProcess),
            ..profile(ExecutionProfileKind::NativeSidecar)
        }
    }

    #[test]
    fn workers_ship_a_script_or_wasm_bundle() {
        assert_eq!(
            profile(ExecutionProfileKind::Worker).validate("calendar"),
            Ok(())
        );
        let wasm = ExecutionProfile {
            entrypoint: Some("dist/calendar.wasm".into()),
            ..profile(ExecutionProfileKind::Worker)
        };
        assert_eq!(wasm.validate("calendar"), Ok(()));
        let binary = ExecutionProfile {
            entrypoint: Some("bin/calendar".into()),
            ..profile(ExecutionProfileKind::Worker)
        };
        assert!(binary.validate("calendar").is_err());
    }

    #[test]
    fn services_are_built_from_the_package_dockerfile() {
        let service = ExecutionProfile {
            dockerfile: Some("service/Dockerfile".into()),
            ..profile(ExecutionProfileKind::SaasService)
        };
        assert_eq!(service.validate("calendar"), Ok(()));
        assert!(
            profile(ExecutionProfileKind::SaasService)
                .validate("calendar")
                .is_err()
        );
        let outside = ExecutionProfile {
            dockerfile: Some("../Dockerfile".into()),
            ..service
        };
        assert!(outside.validate("calendar").is_err());
    }

    #[test]
    fn native_sidecars_choose_one_executable_per_platform() {
        let profile = native();
        assert_eq!(profile.validate("calendar"), Ok(()));
        assert_eq!(
            profile.entrypoint_for(Some("win-x64")),
            Some("bin/win-x64/calendar.exe")
        );
        assert_eq!(profile.entrypoint_for(Some("osx-arm64")), None);
        assert_eq!(profile.entrypoint_for(None), None);

        let both = ExecutionProfile {
            entrypoint: Some("bin/calendar".into()),
            ..native()
        };
        assert!(both.validate("calendar").is_err());
        let mut unknown = native();
        unknown
            .platforms
            .insert("win-x86".into(), "bin/win-x86/calendar.exe".into());
        assert!(unknown.validate("calendar").is_err());
    }

    #[test]
    fn only_native_sidecars_declare_platforms() {
        let mut worker = profile(ExecutionProfileKind::Worker);
        worker.platforms = native().platforms;
        assert!(worker.validate("calendar").is_err());
    }

    #[test]
    fn current_platform_is_a_known_identifier_or_none() {
        assert!(current_platform().is_none_or(|platform| NATIVE_PLATFORMS.contains(&platform)));
    }

    #[test]
    fn omitted_profile_fields_round_trip_but_explicit_nulls_are_invalid() {
        for original in [profile(ExecutionProfileKind::Worker), native()] {
            let json = serde_json::to_value(&original).unwrap();
            assert_eq!(
                serde_json::from_value::<ExecutionProfile>(json.clone()).unwrap(),
                original
            );
            for field in ["entrypoint", "lifecycle", "dockerfile", "legacyRuntimeKind"] {
                let mut invalid = json.clone();
                invalid[field] = serde_json::Value::Null;
                assert!(
                    serde_json::from_value::<ExecutionProfile>(invalid).is_err(),
                    "{field}"
                );
            }
        }
    }
}
