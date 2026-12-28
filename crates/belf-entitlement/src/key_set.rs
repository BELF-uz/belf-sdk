use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use serde::{Deserialize, de::DeserializeOwned};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Purpose {
    Lease,
    Device,
    Publisher,
    Marketplace,
    Organization,
}
impl Purpose {
    fn typ(self) -> &'static str {
        match self {
            Self::Lease => "belf-entitlement-lease-v1",
            Self::Device => "belf-device-proof-v1",
            Self::Publisher | Self::Marketplace => "belf-package-metadata-v1",
            Self::Organization => "belf-organization-trust-policy-v1",
        }
    }
}

#[derive(Default)]
pub struct KeySet(HashMap<String, (Purpose, VerifyingKey)>);
impl KeySet {
    /// Construct from the currently trusted, non-revoked SEC1 public keys.
    pub fn insert(&mut self, kid: &str, purpose: Purpose, sec1: &[u8]) -> Result<(), Error> {
        let key = VerifyingKey::from_sec1_bytes(sec1).map_err(|_| Error::Key)?;
        if !token(kid) || self.0.contains_key(kid) || self.0.values().any(|(_, k)| k == &key) {
            return Err(Error::Key);
        }
        self.0.insert(kid.into(), (purpose, key));
        Ok(())
    }
    pub(crate) fn device_thumbprint(&self, kid: &str) -> Result<String, Error> {
        use sha2::{Digest, Sha256};
        let (Purpose::Device, key) = self.0.get(kid).ok_or(Error::Key)? else {
            return Err(Error::Key);
        };
        Ok(format!(
            "sha256:{:x}",
            Sha256::digest(key.to_encoded_point(false).as_bytes())
        ))
    }

    pub fn revoke(&mut self, kid: &str) {
        self.0.remove(kid);
    }
    pub(crate) fn verify<T: DeserializeOwned>(
        &self,
        compact: &str,
        purpose: Purpose,
    ) -> Result<(String, T), Error> {
        if compact.len() > 65536 {
            return Err(Error::Invalid);
        }
        let (signed, sig) = compact.rsplit_once('.').ok_or(Error::Invalid)?;
        let (head, body) = signed.split_once('.').ok_or(Error::Invalid)?;
        if body.contains('.') {
            return Err(Error::Invalid);
        }
        let header: Header = decode(head)?;
        if header.alg != "ES256" || header.typ != purpose.typ() {
            return Err(Error::Header);
        }
        let (usage, key) = self.0.get(&header.kid).ok_or(Error::Key)?;
        if *usage != purpose {
            return Err(Error::Key);
        }
        let bytes = B64.decode(sig).map_err(|_| Error::Signature)?;
        let signature = Signature::from_slice(&bytes).map_err(|_| Error::Signature)?;
        if signature.normalize_s().is_some() {
            return Err(Error::Signature);
        }
        key.verify(signed.as_bytes(), &signature)
            .map_err(|_| Error::Signature)?;
        Ok((header.kid, decode(body)?))
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    typ: String,
    alg: String,
    kid: String,
}
fn decode<T: DeserializeOwned>(s: &str) -> Result<T, Error> {
    let data = B64.decode(s).map_err(|_| Error::Invalid)?;
    let json = std::str::from_utf8(&data).map_err(|_| Error::Invalid)?;
    serde_json::from_str(json).map_err(|_| Error::Invalid)
}
