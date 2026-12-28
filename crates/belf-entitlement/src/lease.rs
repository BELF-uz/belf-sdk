use super::*;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use std::{collections::BTreeMap, fmt};

pub struct LeaseContext<'a> {
    pub issuer: &'a str,
    pub audience: &'a str,
    pub organization: &'a str,
    pub device: &'a str,
    pub thumbprint: &'a str,
    pub principal_kind: &'a str,
    pub principal_id: &'a str,
    pub assignment_version: u64,
    pub module: &'a str,
    pub version: &'a Version,
    pub package_digest: &'a str,
}
#[derive(Debug)]
pub struct VerifiedEntitlementLease {
    pub jti: String,
    pub expires_at: u64,
    pub permissions: Vec<String>,
    pub limits: BTreeMap<String, u64>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lease {
    schema_version: u8,
    iss: String,
    aud: String,
    jti: String,
    organization_id: String,
    device_id: String,
    device_key_thumbprint: String,
    principal: Principal,
    iat: u64,
    nbf: u64,
    exp: u64,
    offline_grace_seconds: u64,
    modules: Vec<Grant>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Principal {
    kind: String,
    id: String,
    assignment_version: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Grant {
    id: String,
    version_range: String,
    package_digest: String,
    permissions: Vec<String>,
    #[serde(deserialize_with = "limits")]
    limits: BTreeMap<String, u64>,
}

// Struct derives reject duplicate fields. Dynamic limit names need the same rule.
fn limits<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, u64>, D::Error> {
    struct Limits;
    impl<'de> Visitor<'de> for Limits {
        type Value = BTreeMap<String, u64>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("unique named integer limits")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut result = BTreeMap::new();
            while let Some((k, v)) = map.next_entry::<String, u64>()? {
                if !token(&k) || v > MAX_INT || result.insert(k, v).is_some() {
                    return Err(serde::de::Error::custom("invalid limit"));
                }
            }
            Ok(result)
        }
    }
    d.deserialize_map(Limits)
}

pub fn verify_entitlement_jws(
    compact: &str,
    keys: &KeySet,
    c: &LeaseContext<'_>,
    now: u64,
) -> Result<VerifiedEntitlementLease, Error> {
    let (_, l): (_, Lease) = keys.verify(compact, Purpose::Lease)?;
    if l.schema_version != 1
        || !text(&l.iss)
        || !token(&l.aud)
        || !token(&l.jti)
        || !token(&l.organization_id)
        || !token(&l.device_id)
        || !token(&l.principal.id)
        || l.principal.assignment_version > MAX_INT
        || !matches!(l.principal.kind.as_str(), "user" | "device" | "service")
        || !(1..=259200).contains(&l.offline_grace_seconds)
    {
        return Err(Error::Invalid);
    }
    window(l.iat, l.nbf, l.exp, now, l.offline_grace_seconds)?;
    if l.iss != c.issuer
        || l.aud != c.audience
        || l.organization_id != c.organization
        || l.device_id != c.device
        || !matches_digest(&l.device_key_thumbprint, c.thumbprint)
        || l.principal.kind != c.principal_kind
        || l.principal.id != c.principal_id
        || l.principal.assignment_version != c.assignment_version
    {
        return Err(Error::Binding);
    }
    let mut seen = HashSet::new();
    let mut selected = None;
    for grant in l.modules {
        if !module_id(&grant.id)
            || !seen.insert(grant.id.clone())
            || !digest(&grant.package_digest)
            || !unique(&grant.permissions)
        {
            return Err(Error::Invalid);
        }
        let versions = range(&grant.version_range)?;
        if grant.id == c.module
            && versions.matches(c.version)
            && matches_digest(&grant.package_digest, c.package_digest)
        {
            selected = Some(grant);
        }
    }
    let grant = selected.ok_or(Error::Binding)?;
    Ok(VerifiedEntitlementLease {
        jti: l.jti,
        expires_at: l.exp,
        permissions: grant.permissions,
        limits: grant.limits,
    })
}
