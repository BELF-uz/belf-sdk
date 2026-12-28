use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Proof {
    schema_version: u8,
    domain: String,
    nonce: String,
    lease_jti: String,
    module_id: String,
    module_version: String,
    package_digest: String,
    request_id: String,
}
pub struct ProofContext<'a> {
    /// Trusted ID of the enrolled device key bound to the verified lease.
    pub device_kid: &'a str,
    /// SHA-256 of the uncompressed SEC1 point, taken from the verified lease.
    pub lease_thumbprint: &'a str,
    pub nonce: &'a str,
    pub lease_jti: &'a str,
    pub module: &'a str,
    pub version: &'a Version,
    pub package_digest: &'a str,
    pub request_id: &'a str,
    /// Atomically consume the unexpired challenge. Return false on storage errors.
    pub consume: &'a mut dyn FnMut(&str) -> bool,
}
pub fn verify_device_proof(
    proof: &str,
    keys: &KeySet,
    c: &mut ProofContext<'_>,
) -> Result<(), Error> {
    let (kid, p): (String, Proof) = keys.verify(proof, Purpose::Device)?;
    if p.schema_version != 1
        || p.domain != "belf-device-proof-v1"
        || !module_id(&p.module_id)
        || !token(&p.request_id)
        || !token(&p.lease_jti)
        || !(22..=128).contains(&p.nonce.len())
        || B64.decode(&p.nonce).is_err()
    {
        return Err(Error::Invalid);
    }
    if kid != c.device_kid
        || !matches_digest(&keys.device_thumbprint(&kid)?, c.lease_thumbprint)
        || p.nonce != c.nonce
        || p.lease_jti != c.lease_jti
        || p.module_id != c.module
        || p.module_version != c.version.to_string()
        || !matches_digest(&p.package_digest, c.package_digest)
        || p.request_id != c.request_id
    {
        return Err(Error::Binding);
    }
    if !(c.consume)(&p.nonce) {
        return Err(Error::Replay);
    }
    Ok(())
}
