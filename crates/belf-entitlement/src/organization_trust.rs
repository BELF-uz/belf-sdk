use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Policy {
    schema_version: u8,
    iss: String,
    aud: String,
    organization_id: String,
    iat: u64,
    nbf: u64,
    exp: u64,
    purpose: String,
    package_key_ids: Vec<String>,
}

pub struct TrustContext<'a> {
    pub issuer: &'a str,
    pub audience: &'a str,
    pub organization: &'a str,
}
#[derive(Debug)]
pub struct VerifiedOrganizationTrustPolicy {
    organization: String,
    expires: u64,
    ids: Vec<String>,
}
impl VerifiedOrganizationTrustPolicy {
    /// Only authorizes a package key already enrolled by the host.
    pub fn allows_package_key(&self, org: &str, kid: &str, now: u64) -> bool {
        self.organization == org && now < self.expires && self.ids.iter().any(|s| s == kid)
    }
}
pub fn verify_organization_trust_policy(
    compact: &str,
    keys: &KeySet,
    c: &TrustContext<'_>,
    now: u64,
) -> Result<VerifiedOrganizationTrustPolicy, Error> {
    let (_, p): (_, Policy) = keys.verify(compact, Purpose::Organization)?;
    if p.schema_version != 1
        || !text(&p.iss)
        || !token(&p.aud)
        || !token(&p.organization_id)
        || p.purpose != "package-verification"
        || p.package_key_ids.is_empty()
        || !unique(&p.package_key_ids)
    {
        return Err(Error::Invalid);
    }
    window(p.iat, p.nbf, p.exp, now, 900)?;
    if p.iss != c.issuer || p.aud != c.audience || p.organization_id != c.organization {
        return Err(Error::Binding);
    }
    Ok(VerifiedOrganizationTrustPolicy {
        organization: p.organization_id,
        expires: p.exp,
        ids: p.package_key_ids,
    })
}
