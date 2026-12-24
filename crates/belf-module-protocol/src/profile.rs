//! Shared execution descriptors. Deployment approval is a host responsibility.
use crate::is_canonical_module_id;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExecutionProfileKind {
    NativeSidecar,
    SaasService,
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

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutionProfile {
    pub id: String,
    pub kind: ExecutionProfileKind,
    pub language: String,
    pub entrypoint: String,
    pub transport: ExecutionTransport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<ServiceLifecycle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Registry-only compatibility record, never an approved service image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_runtime_kind: Option<String>,
}

impl ExecutionProfile {
    pub fn validate(&self, module_id: &str) -> Result<(), &'static str> {
        use ExecutionProfileKind::*;
        use ExecutionTransport::*;
        use ServiceLifecycle::*;
        if !is_canonical_module_id(&self.id) || self.language.trim().is_empty() {
            return Err("expected a canonical profile ID and a nonempty language");
        }
        if self.entrypoint.split('/').any(|s| {
            matches!(s, "" | "." | "..")
                || s.contains(['\\', ':'])
                || s.chars().any(char::is_control)
        }) {
            return Err("profile entrypoint must be module-relative");
        }
        match self.kind {
            NativeSidecar => {
                if self.image.is_some()
                    || self.origin.is_some()
                    || self.legacy_runtime_kind.is_some()
                    || !matches!(
                        (self.lifecycle, self.transport),
                        (Some(ChildProcess), Stdio) | (Some(SystemService), NamedPipe | UnixSocket)
                    )
                {
                    return Err(
                        "native-sidecar requires child-process/stdio or system-service/named-pipe or unix-socket",
                    );
                }
            }
            SaasService => {
                if self.transport != Https || self.lifecycle.is_some() || self.origin.is_some() {
                    return Err(
                        "saas-service requires HTTPS without native lifecycle or web origin",
                    );
                }
                match (self.image.as_deref(), self.legacy_runtime_kind.as_deref()) {
                    (Some(image), None) if pinned_image(image) => (),
                    (None, Some("node" | "remote" | "wasm")) if self.id == "legacy" => (),
                    _ => return Err("saas-service image must be pinned by SHA-256 digest"),
                }
            }
            WebExtension => {
                if self.transport != Https
                    || self.lifecycle.is_some()
                    || self.image.is_some()
                    || self.legacy_runtime_kind.is_some()
                    || !self
                        .origin
                        .as_deref()
                        .is_some_and(|o| isolated_origin(o, module_id))
                {
                    return Err(
                        "web-extension requires an isolated HTTPS origin prefixed with its module ID",
                    );
                }
            }
        }
        Ok(())
    }
}

fn pinned_image(image: &str) -> bool {
    let Some((name, digest)) = image.split_once("@sha256:") else {
        return false;
    };
    name.split('/').all(|part| {
        let alphanumeric = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        part.as_bytes().first().is_some_and(alphanumeric)
            && part.as_bytes().last().is_some_and(alphanumeric)
            && part
                .bytes()
                .all(|b| alphanumeric(&b) || matches!(b, b'.' | b'_' | b'-'))
    }) && digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

// Only the portable DNS form is supported. The host must additionally compare
// against its actual application origin and the approved deployment allowlist.
fn isolated_origin(origin: &str, module_id: &str) -> bool {
    let Some(host) = origin.strip_prefix("https://") else {
        return false;
    };
    host.len() <= 253
        && host != "cloud.belf.uz"
        && host.split('.').next() == Some(module_id)
        && host.split('.').count() >= 3
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}
