//! Verification only. Trust roots, current enrollment and the replay store
//! come from the host, never from a signed payload.
mod device_proof;
mod key_set;
mod lease;
mod organization_trust;
mod package_metadata;

pub use device_proof::*;
pub use key_set::{KeySet, Purpose};
pub use lease::*;
pub use organization_trust::*;
pub use package_metadata::*;

use belf_module_protocol::is_canonical_module_id as module_id;
use semver::{Version, VersionReq};
use std::collections::HashSet;
use subtle::ConstantTimeEq;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("invalid v1 encoding or claims")]
    Invalid,
    #[error("unsupported protected header")]
    Header,
    #[error("untrusted signing key")]
    Key,
    #[error("invalid signature")]
    Signature,
    #[error("outside permitted time window")]
    Time,
    #[error("binding mismatch")]
    Binding,
    #[error("nonce unavailable or already used")]
    Replay,
    #[error("artifact mismatch")]
    Artifact,
}

fn token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._:-".contains(&c))
}
fn text(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && !s.contains(['\r', '\n'])
}
fn unique(values: &[String]) -> bool {
    let mut seen = HashSet::new();
    values.iter().all(|v| token(v) && seen.insert(v))
}
fn hex(s: &str) -> bool {
    s.bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn digest(s: &str) -> bool {
    s.strip_prefix("sha256:")
        .is_some_and(|v| v.len() == 64 && hex(v))
}
fn matches_digest(a: &str, b: &str) -> bool {
    digest(a) && bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}
fn range(s: &str) -> Result<VersionReq, Error> {
    if !text(s) {
        return Err(Error::Invalid);
    }
    // The design uses whitespace-separated comparisons. The Rust semver
    // parser expects commas between them.
    let value = if s.contains(',') {
        s.to_owned()
    } else {
        s.split_ascii_whitespace().collect::<Vec<_>>().join(", ")
    };
    VersionReq::parse(&value).map_err(|_| Error::Invalid)
}
const MAX_INT: u64 = 9_007_199_254_740_991;
fn window(iat: u64, nbf: u64, exp: u64, now: u64, max: u64) -> Result<(), Error> {
    if exp > MAX_INT
        || iat >= exp
        || nbf >= exp
        || exp - iat > max
        || iat > now.saturating_add(300)
        || nbf > now.saturating_add(300)
        || now >= exp
    {
        return Err(Error::Time);
    }
    Ok(())
}
