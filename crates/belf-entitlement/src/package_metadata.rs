use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PackageMetadata {
    pub schema_version: u8,
    pub artifact_kind: String,
    pub module_id: String,
    pub version: String,
    pub profile: String,
    pub os: String,
    pub architecture: String,
    pub package_digest: String,
    pub byte_length: u64,
    pub source_repository: String,
    pub source_commit: String,
    pub sdk_commit: String,
    pub module_protocol_version: u8,
    pub client_version_range: String,
    pub core_version_range: String,
    pub publisher_id: String,
    pub publisher_key_id: String,
    pub sbom_digest: String,
    pub workflow: String,
    pub created_at: u64,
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
    let (kid, m): (String, PackageMetadata) = keys.verify(compact, Purpose::Publisher)?;
    let hash = format!("sha256:{:x}", Sha256::digest(artifact));
    if artifact.is_empty()
        || m.byte_length != artifact.len() as u64
        || !matches_digest(&hash, &m.package_digest)
    {
        return Err(Error::Artifact);
    }
    m.validate()?;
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

impl PackageMetadata {
    pub fn validate(&self) -> Result<(), Error> {
        let m = self;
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
            || ![m.source_commit.as_str(), m.sdk_commit.as_str()]
                .iter()
                .all(|s| matches!(s.len(), 40 | 64) && hex(s))
        {
            return Err(Error::Invalid);
        }

        if !token(&m.publisher_key_id)
            || !digest(&m.package_digest)
            || !(1..=MAX_INT).contains(&m.byte_length)
        {
            return Err(Error::Invalid);
        }
        Version::parse(&m.version).map_err(|_| Error::Invalid)?;
        range(&m.client_version_range)?;
        range(&m.core_version_range)?;
        Ok(())
    }
    /// v1 has flat ASCII field names, strings and safe nonnegative integers.
    pub fn canonical(&self) -> Result<Vec<u8>, Error> {
        self.validate()?;
        let sorted: std::collections::BTreeMap<String, serde_json::Value> =
            serde_json::from_value(serde_json::to_value(self).map_err(|_| Error::Invalid)?)
                .map_err(|_| Error::Invalid)?;
        serde_json::to_vec(&sorted).map_err(|_| Error::Invalid)
    }
}

/// Both signatures must cover the identical canonical v1 bytes.
pub fn verify_marketplace<'a>(
    publisher: &str,
    review: &str,
    artifact: &'a [u8],
    keys: &KeySet,
    c: &PackageContext<'_>,
) -> Result<VerifiedPackage<'a>, Error> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
    let verified = verify_package_metadata(publisher, artifact, keys, c)?;
    let (_, metadata): (_, PackageMetadata) = keys.verify(review, Purpose::Marketplace)?;
    let expected = B64.encode(metadata.canonical()?);
    if [publisher, review]
        .iter()
        .any(|s| s.split('.').nth(1) != Some(expected.as_str()))
    {
        return Err(Error::Binding);
    }
    Ok(verified)
}
