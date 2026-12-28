//! Detached signing: build inputs come from CI, trust inputs from the host.
use crate::{ModuleManifest, PackageError};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use belf_entitlement::{
    Error, KeySet, PackageContext, PackageMetadata, Purpose, TrustContext, verify_marketplace,
    verify_organization_trust_policy, verify_package_metadata,
};
use serde::Deserialize;
use std::{
    fs::File,
    io::{self, Read},
    path::{Component, Path},
    time::{SystemTime, UNIX_EPOCH},
};

pub struct PackageBuildContext {
    pub profile: String,
    pub os: String,
    pub architecture: String,
    pub source_repository: String,
    pub source_commit: String,
    pub sdk_commit: String,
    pub publisher_id: String,
    pub publisher_key_id: String,
    pub sbom_digest: String,
    pub workflow: String,
    pub created_at: u64,
}
impl PackageBuildContext {
    pub(crate) fn prepare(&self, m: &ModuleManifest) -> Result<PackageMetadata, PackageError> {
        let profiles = m
            .normalized_execution_profiles()
            .map_err(|_| Error::Invalid)?;
        let profile = profiles
            .iter()
            .find(|p| p.id == self.profile)
            .ok_or(Error::Binding)?;
        let platform = match self.os.as_str() {
            "windows" => "win",
            "macos" => "osx",
            other => other,
        };
        if !profile.platforms.is_empty()
            && profile
                .entrypoint_for(Some(&format!("{platform}-{}", self.architecture)))
                .is_none()
        {
            return Err(Error::Binding.into());
        }
        Ok(PackageMetadata {
            schema_version: 1,
            artifact_kind: "module".into(),
            module_id: m.id.to_string(),
            version: m.version.clone(),
            profile: self.profile.clone(),
            os: self.os.clone(),
            architecture: self.architecture.clone(),
            package_digest: String::new(),
            byte_length: 0,
            source_repository: self.source_repository.clone(),
            source_commit: self.source_commit.clone(),
            sdk_commit: self.sdk_commit.clone(),
            module_protocol_version: m
                .compatibility
                .protocol
                .try_into()
                .map_err(|_| Error::Invalid)?,
            client_version_range: m
                .client_requirements
                .as_ref()
                .map_or_else(|| "*".into(), |c| c.version.clone()),
            core_version_range: m.compatibility.core.clone(),
            publisher_id: self.publisher_id.clone(),
            publisher_key_id: self.publisher_key_id.clone(),
            sbom_digest: self.sbom_digest.clone(),
            workflow: self.workflow.clone(),
            created_at: self.created_at,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Jwk {
    kid: String,
    kty: String,
    crv: String,
    alg: String,
    x: String,
    y: String,
    role: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Trust {
    keys: Vec<Jwk>,
    module_id: String,
    version: String,
    profile: String,
    os: String,
    architecture: String,
    client: String,
    core: String,
    publisher_id: String,
    publisher_key_id: String,
    channel: Channel,
}
#[derive(Deserialize)]
#[serde(tag = "kind", deny_unknown_fields, rename_all = "camelCase")]
enum Channel {
    Marketplace,
    Enterprise {
        organization: String,
        issuer: String,
        audience: String,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Envelopes {
    publisher: String,
    belf: Option<String>,
    organization_policy: Option<String>,
}

fn check(artifact: &[u8], envelopes: Envelopes, trust: Trust, now: u64) -> Result<String, Error> {
    let mut keys = KeySet::default();
    for k in trust.keys {
        if k.kty != "EC" || k.alg != "ES256" || k.crv != "P-256" {
            return Err(Error::Key);
        }
        let role = match k.role.as_str() {
            "publisher" => Purpose::Publisher,
            "belf" => Purpose::Marketplace,
            "organization" => Purpose::Organization,
            _ => return Err(Error::Key),
        };
        let mut point = vec![4];
        for coordinate in [k.x, k.y] {
            let bytes = B64.decode(coordinate).map_err(|_| Error::Key)?;
            if bytes.len() != 32 {
                return Err(Error::Key);
            }
            point.extend(bytes);
        }
        keys.insert(&k.kid, role, &point)?;
    }
    let c = PackageContext {
        kind: "module",
        module: &trust.module_id,
        version: &trust.version.parse().map_err(|_| Error::Invalid)?,
        profile: &trust.profile,
        os: &trust.os,
        architecture: &trust.architecture,
        client: &trust.client.parse().map_err(|_| Error::Invalid)?,
        core: &trust.core.parse().map_err(|_| Error::Invalid)?,
        publisher: &trust.publisher_id,
        publisher_kid: &trust.publisher_key_id,
    };
    let verified = match (trust.channel, envelopes.belf, envelopes.organization_policy) {
        (Channel::Marketplace, Some(review), None) => {
            verify_marketplace(&envelopes.publisher, &review, artifact, &keys, &c)?
        }
        (
            Channel::Enterprise {
                organization,
                issuer,
                audience,
            },
            None,
            Some(policy),
        ) => {
            let context = TrustContext {
                issuer: &issuer,
                audience: &audience,
                organization: &organization,
            };
            let policy = verify_organization_trust_policy(&policy, &keys, &context, now)?;
            if !policy.allows_package_key(&organization, c.publisher_kid, now) {
                return Err(Error::Binding);
            }
            verify_package_metadata(&envelopes.publisher, artifact, &keys, &c)?
        }
        _ => return Err(Error::Binding),
    };
    Ok(verified.digest)
}

// Open each component relative to its pinned directory. Never re-open a checked path.
#[cfg(unix)]
fn open_regular(path: &Path) -> io::Result<File> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::ffi::OsStrExt,
        },
    };
    let mut file = File::open(if path.is_absolute() { "/" } else { "." })?;
    for part in path.components() {
        let name = match part {
            Component::RootDir | Component::CurDir => continue,
            Component::Normal(name) => CString::new(name.as_bytes())?,
            _ => return Err(io::Error::other("unsafe path")),
        };
        // SAFETY: directory fd and terminated component are live through openat.
        let fd = unsafe {
            libc::openat(
                file.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat returned a new, owned descriptor.
        file = unsafe { File::from_raw_fd(fd) };
    }
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("regular file required"));
    }
    Ok(file)
}
#[cfg(not(unix))]
fn open_regular(_path: &Path) -> io::Result<File> {
    Err(io::Error::other(
        "path verification requires a Unix release runner",
    ))
}

fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_regular(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("verification input too large"));
    }
    Ok(bytes)
}

/// The host supplies a trusted JWKS with target pins, independently of the package.
/// This reports the verified digest only. It never extracts or installs files.
pub fn verify_promotion(
    artifact: &Path,
    metadata: &Path,
    keys: &Path,
) -> Result<String, Box<dyn std::error::Error>> {
    let trust = serde_json::from_slice(&read(keys, 262144)?)?;
    let envelopes = serde_json::from_slice(&read(metadata, 262144)?)?;
    let bytes = read(artifact, 512 * 1024 * 1024)?;
    Ok(check(
        &bytes,
        envelopes,
        trust,
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{Signature, SigningKey, signature::Signer};
    use rand_core::OsRng;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    fn public(key: &SigningKey, id: &str, role: &str) -> Value {
        let point = key.verifying_key().to_encoded_point(false);
        json!({"kty":"EC","crv":"P-256","alg":"ES256","kid":id,"role":role,"x":B64.encode(point.x().unwrap()),"y":B64.encode(point.y().unwrap())})
    }
    fn sign(key: &SigningKey, id: &str, typ: &str, body: &[u8]) -> String {
        let header = json!({"kid":id,"typ":typ,"alg":"ES256"}).to_string();
        let input = format!("{}.{}", B64.encode(header), B64.encode(body));
        let sig: Signature = key.sign(input.as_bytes());
        format!(
            "{input}.{}",
            B64.encode(sig.normalize_s().unwrap_or(sig).to_bytes())
        )
    }
    #[test]
    fn promotion_binds_artifact_target_and_channel() {
        let publisher = SigningKey::random(&mut OsRng);
        let reviewer = SigningKey::random(&mut OsRng);
        let org = SigningKey::random(&mut OsRng);
        let artifact = b"sample";
        let mut m: PackageMetadata = serde_json::from_str(include_str!(
            "../../../fixtures/security/v1/package-metadata.json"
        ))
        .unwrap();
        m.byte_length = artifact.len() as u64;
        m.package_digest = format!("sha256:{:x}", Sha256::digest(artifact));
        let kid = "fixture-publisher";
        let typ = "belf-package-metadata-v1";
        let canonical = m.canonical().unwrap();
        let a = sign(&publisher, kid, typ, &canonical);
        let b = sign(&reviewer, "review", typ, &canonical);
        let trust = json!({"keys":[public(&publisher,kid,"publisher"),public(&reviewer,"review","belf"),public(&org,"root","organization")],
 "moduleId":m.module_id,"version":m.version,"profile":m.profile,"os":m.os,"architecture":m.architecture,"core":"1.0.0","client":"1.5.0","publisherId":m.publisher_id,"publisherKeyId":kid,"channel":{"kind":"marketplace"}});
        let envelopes = json!({"publisher":a,"belf":b});
        let run = |bytes: &[u8], e: &Value, t: &Value| {
            check(
                bytes,
                serde_json::from_value(e.clone()).unwrap(),
                serde_json::from_value(t.clone()).unwrap(),
                1797800000,
            )
        };
        assert_eq!(run(artifact, &envelopes, &trust).unwrap(), m.package_digest);
        assert_eq!(run(b"tamper", &envelopes, &trust), Err(Error::Artifact));
        for (field, bad) in [
            ("architecture", "arm64"),
            ("os", "linux"),
            ("profile", "other"),
            ("version", "0.0.9"),
            ("client", "0.1.0"),
            ("core", "2.0.0"),
        ] {
            let mut t = trust.clone();
            t[field] = json!(bad);
            assert_eq!(run(artifact, &envelopes, &t), Err(Error::Binding));
        }
        assert!(run(artifact, &json!({"publisher":a,"belf":a}), &trust).is_err());
        let pretty = serde_json::to_vec_pretty(&m).unwrap();
        let noncanonical = json!({"publisher":sign(&publisher,kid,typ,&pretty),"belf":sign(&reviewer,"review",typ,&pretty)});
        assert_eq!(run(artifact, &noncanonical, &trust), Err(Error::Binding));
        m.workflow = "different".into();
        let other = sign(&reviewer, "review", typ, &m.canonical().unwrap());
        assert_eq!(
            run(artifact, &json!({"publisher":a,"belf":other}), &trust),
            Err(Error::Binding)
        );
        let policy = sign(
            &org,
            "root",
            "belf-organization-trust-policy-v1",
            include_bytes!("../../../fixtures/security/v1/organization-trust-policy.json"),
        );
        let enterprise = json!({"publisher":a,"organizationPolicy":policy});
        assert!(run(artifact, &enterprise, &trust).is_err());
        let mut local = trust;
        local["channel"] = json!({"kind":"enterprise","issuer":"https://cloud.belf.uz","organization":"org-1","audience":"belf-package-installer"});
        assert!(run(artifact, &enterprise, &local).is_ok());
        assert!(run(artifact, &envelopes, &local).is_err());
        local["channel"]["organization"] = json!("org-2");
        assert!(run(artifact, &enterprise, &local).is_err());
    }
}
