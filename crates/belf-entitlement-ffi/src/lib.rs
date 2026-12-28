//! One verification policy for all native bindings. No ambient keys or I/O.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use belf_entitlement::{Error, KeySet, LeaseContext, Purpose, verify_entitlement_jws};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    compact: String,
    context: Context,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Context {
    kid: String,
    sec1: String,
    now: u64,
    version: String,
    iss: String,
    aud: String,
    organization_id: String,
    device_id: String,
    device_key_thumbprint: String,
    principal: Principal,
    module: String,
    package_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Principal {
    kind: String,
    id: String,
    assignment_version: u64,
}

fn verify(input: &[u8]) -> Result<Value, Error> {
    let Request {
        compact,
        context: c,
    } = serde_json::from_slice(input).map_err(|_| Error::Invalid)?;
    let mut keys = KeySet::default();
    keys.insert(
        &c.kid,
        Purpose::Lease,
        &B64.decode(c.sec1).map_err(|_| Error::Key)?,
    )?;
    let version = c.version.parse().map_err(|_| Error::Invalid)?;
    let context = LeaseContext {
        issuer: &c.iss,
        audience: &c.aud,
        organization: &c.organization_id,
        device: &c.device_id,
        thumbprint: &c.device_key_thumbprint,
        principal_kind: &c.principal.kind,
        principal_id: &c.principal.id,
        assignment_version: c.principal.assignment_version,
        module: &c.module,
        version: &version,
        package_digest: &c.package_digest,
    };
    let grant = verify_entitlement_jws(&compact, &keys, &context, c.now)?;
    Ok(
        json!({"code":"Ok","claims":{"jti":grant.jti,"expiresAt":grant.expires_at,
 "permissions":grant.permissions,"limits":grant.limits}}),
    )
}

/// Writes exactly the returned number of UTF-8 bytes. Zero indicates ABI failure.
/// # Safety
/// Caller owns readable input and writable output of the stated lengths for
/// this call. Buffers must be non-overlapping. No pointers are retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn belf_verify_lease_v1(
    input: *const u8,
    len: usize,
    output: *mut u8,
    capacity: usize,
) -> usize {
    if input.is_null() || output.is_null() || len > 131072 {
        return 0;
    }
    std::panic::catch_unwind(|| {
        // SAFETY: guaranteed by the caller contract above.
        let request = unsafe { std::slice::from_raw_parts(input, len) };
        let result = verify(request)
            .unwrap_or_else(|e| json!({"code":format!("{e:?}")}))
            .to_string();
        if result.len() > capacity {
            return 0;
        }
        // SAFETY: checked capacity; caller owns disjoint buffers.
        unsafe { std::ptr::copy_nonoverlapping(result.as_ptr(), output, result.len()) };
        result.len()
    })
    .unwrap_or(0)
}

#[test]
fn short_output_is_untouched() {
    let mut out = [42u8; 1];
    // SAFETY: independent buffers, both live throughout the call.
    assert_eq!(
        unsafe { belf_verify_lease_v1(b"{}".as_ptr(), 2, out.as_mut_ptr(), 1) },
        0
    );
    assert_eq!(out, [42]);
}
