use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Metadata {
    schema_version: u8,
    artifact_kind: String,
    module_id: String,
    version: String,
    profile: String,
    os: String,
    architecture: String,
    package_digest: String,
    byte_length: u64,
    source_repository: String,
    source_commit: String,
    sdk_commit: String,
    module_protocol_version: u8,
    client_version_range: String,
    core_version_range: String,
    publisher_id: String,
    publisher_key_id: String,
    sbom_digest: String,
    workflow: String,
    created_at: u64,
}
pub struct PackageContext<'a> {
    pub kind: &'a str,
    pub module: &'a str,
    pub version: &'a Version,
    pub profile: &'a str,
    pub os: &'a str,
    pub architecture: &'a str,
    pub client: &'a Version,
    pub core: &'a Version,
    pub publisher: &'a str,
    pub publisher_kid: &'a str,
}
/// Publisher verification only. Marketplace review is a separate authorization.
/// Consume the borrowed bytes directly; never reopen a path after verification.
#[derive(Debug)]
pub struct VerifiedPackage<'a> {
    pub bytes: &'a [u8],
    pub digest: String,
}
pub fn verify_package_metadata<'a>(
    compact: &str,
    artifact: &'a [u8],
    keys: &KeySet,
    c: &PackageContext<'_>,
) -> Result<VerifiedPackage<'a>, Error> {
    let (kid, m): (String, Metadata) = keys.verify(compact, Purpose::Publisher)?;
    let hash = format!("sha256:{:x}", Sha256::digest(artifact));
    if artifact.is_empty()
        || m.byte_length != artifact.len() as u64
        || !matches_digest(&hash, &m.package_digest)
    {
        return Err(Error::Artifact);
    }
    if m.schema_version != 1
        || m.module_protocol_version != 1
        || m.created_at > MAX_INT
        || !matches!(m.artifact_kind.as_str(), "client" | "module")
        || !module_id(&m.module_id)
        || !module_id(&m.profile)
        || !token(&m.os)
        || !token(&m.architecture)
        || !token(&m.publisher_id)
        || !text(&m.source_repository)
        || !text(&m.workflow)
        || !digest(&m.sbom_digest)
        || ![m.source_commit, m.sdk_commit]
            .iter()
            .all(|s| matches!(s.len(), 40 | 64) && hex(s))
    {
        return Err(Error::Invalid);
    }
    if kid != m.publisher_key_id
        || kid != c.publisher_kid
        || m.publisher_id != c.publisher
        || m.artifact_kind != c.kind
        || m.module_id != c.module
        || m.version != c.version.to_string()
        || m.profile != c.profile
        || m.os != c.os
        || m.architecture != c.architecture
        || !range(&m.client_version_range)?.matches(c.client)
        || !range(&m.core_version_range)?.matches(c.core)
    {
        return Err(Error::Binding);
    }
    Ok(VerifiedPackage {
        bytes: artifact,
        digest: hash,
    })
}
