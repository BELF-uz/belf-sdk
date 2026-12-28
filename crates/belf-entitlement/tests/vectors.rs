use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use belf_entitlement::*;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use rand_core::OsRng;
use semver::Version;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const NOW: u64 = 1797800000;
const NONCE: &str = "AAECAwQFBgcICQoLDA0ODw";
const KID: &str = "fixture-publisher";
const LEASE: &str = include_str!("../../../fixtures/security/v1/entitlement-lease.json");
const PROOF: &str = include_str!("../../../fixtures/security/v1/device-proof.json");
const POLICY: &str = include_str!("../../../fixtures/security/v1/organization-trust-policy.json");
const PACKAGE: &str = include_str!("../../../fixtures/security/v1/package-metadata.json");

struct Fixture {
    signer: SigningKey,
    keys: KeySet,
    header: Value,
}
impl Fixture {
    fn new(purpose: Purpose, typ: &str) -> Self {
        let signer = SigningKey::random(&mut OsRng);
        let mut keys = KeySet::default();
        keys.insert(
            KID,
            purpose,
            signer.verifying_key().to_encoded_point(false).as_bytes(),
        )
        .unwrap();
        Self {
            signer,
            keys,
            header: json!({"typ":typ,"kid":KID,"alg":"ES256"}),
        }
    }
    fn sign(&self, header: &str, body: &[u8]) -> String {
        let input = format!("{}.{}", B64.encode(header), B64.encode(body));
        let sig: Signature = self.signer.sign(input.as_bytes());
        format!(
            "{input}.{}",
            B64.encode(sig.normalize_s().unwrap_or(sig).to_bytes())
        )
    }
    fn signed(&self, body: &str) -> String {
        self.sign(&self.header.to_string(), body.as_bytes())
    }
}
fn lease_context<'a>(version: &'a Version, thumb: &'a str, digest: &'a str) -> LeaseContext<'a> {
    LeaseContext {
        issuer: "https://cloud.belf.uz",
        audience: "belf-native-module",
        organization: "org-1",
        device: "device-1",
        thumbprint: thumb,
        principal_kind: "device",
        principal_id: "principal-1",
        assignment_version: 7,
        module: "calendar",
        version,
        package_digest: digest,
    }
}
#[test]
fn lease_is_bound_to_identity_artifact_assignment_and_window() {
    let mut f = Fixture::new(Purpose::Lease, "belf-entitlement-lease-v1");
    let data: Value = serde_json::from_str(LEASE).unwrap();
    let v = Version::new(0, 1, 0);
    let c = lease_context(
        &v,
        data["deviceKeyThumbprint"].as_str().unwrap(),
        data["modules"][0]["packageDigest"].as_str().unwrap(),
    );
    let signed = f.signed(LEASE);
    let grant = verify_entitlement_jws(&signed, &f.keys, &c, NOW).unwrap();
    assert_eq!(grant.permissions, ["calendar.read"]);
    assert_eq!(
        verify_entitlement_jws(&signed, &f.keys, &c, NOW + 86400).unwrap_err(),
        Error::Time
    );
    for (path, change) in [
        ("/iss", json!("wrong")),
        ("/aud", json!("browser")),
        ("/deviceId", json!("other")),
        ("/deviceKeyThumbprint", json!(c.package_digest)),
        ("/organizationId", json!("other")),
        ("/principal/assignmentVersion", json!(8)),
        ("/principal/id", json!("other")),
        ("/modules/0/id", json!("other")),
        ("/modules/0/versionRange", json!(">=2.0.0")),
        ("/modules/0/packageDigest", json!(c.thumbprint)),
        ("/schemaVersion", json!(2)),
        ("/nbf", json!(NOW + 301)),
        ("/iat", json!(NOW + 301)),
        ("/exp", json!(NOW + 86401)),
        ("/offlineGraceSeconds", json!(259201)),
        ("/modules", json!([data["modules"][0], data["modules"][0]])),
    ] {
        let mut bad = data.clone();
        *bad.pointer_mut(path).unwrap() = change;
        assert!(
            verify_entitlement_jws(&f.signed(&bad.to_string()), &f.keys, &c, NOW).is_err(),
            "{path}"
        );
    }
    f.keys.revoke(KID);
    assert_eq!(
        verify_entitlement_jws(&signed, &f.keys, &c, NOW).unwrap_err(),
        Error::Key
    );
}

#[test]
fn strict_wire_format_and_key_purpose() {
    let f = Fixture::new(Purpose::Lease, "belf-entitlement-lease-v1");
    let v = Version::new(0, 1, 0);
    let data: Value = serde_json::from_str(LEASE).unwrap();
    let c = lease_context(
        &v,
        data["deviceKeyThumbprint"].as_str().unwrap(),
        data["modules"][0]["packageDigest"].as_str().unwrap(),
    );
    let h = f.header.to_string();
    let original = f.signed(LEASE);
    let (input, sig) = original.rsplit_once('.').unwrap();
    let mut sig_bytes = B64.decode(sig).unwrap();
    sig_bytes[0] ^= 1;
    for invalid in [
        f.sign(&h.replace("ES256", "none"), LEASE.as_bytes()),
        f.sign(&h.replace(KID, "unknown"), LEASE.as_bytes()),
        f.sign(
            &h.replacen('{', r#"{"crit":["unknown"],"#, 1),
            LEASE.as_bytes(),
        ),
        f.sign(&h.replacen('{', r#"{"alg":"ES256","#, 1), LEASE.as_bytes()),
        f.sign(&h, &[255]),
        f.signed(&LEASE.replacen('{', r#"{"schemaVersion":1,"#, 1)),
        f.signed(&LEASE.replace("{}", r#"{"cap":1,"cap":2}"#)),
        format!("{input}.{}", B64.encode(sig_bytes)),
        format!("{input}.{sig}="),
        format!("{input}.{}", B64.encode([0; 63])),
    ] {
        assert!(verify_entitlement_jws(&invalid, &f.keys, &c, NOW).is_err())
    }
    let wrong = Fixture::new(Purpose::Publisher, "belf-entitlement-lease-v1");
    assert_eq!(
        verify_entitlement_jws(&wrong.signed(LEASE), &wrong.keys, &c, NOW).unwrap_err(),
        Error::Key
    );
}
#[test]
fn device_challenge_is_consumed_once_after_binding_checks() {
    let f = Fixture::new(Purpose::Device, "belf-device-proof-v1");
    let data: Value = serde_json::from_str(PROOF).unwrap();
    let mut used = false;
    let mut consume = |_: &str| !std::mem::replace(&mut used, true);
    let bound = format!(
        "sha256:{:x}",
        Sha256::digest(f.signer.verifying_key().to_encoded_point(false).as_bytes())
    );
    let mut ctx = ProofContext {
        lease_thumbprint: "wrong",
        device_kid: KID,
        nonce: NONCE,
        lease_jti: "lease-1",
        module: "calendar",
        version: &Version::new(0, 1, 0),
        package_digest: data["packageDigest"].as_str().unwrap(),
        request_id: "request-1",
        consume: &mut consume,
    };
    assert_eq!(
        verify_device_proof(&f.signed(PROOF), &f.keys, &mut ctx),
        Err(Error::Binding)
    );
    ctx.lease_thumbprint = &bound;
    for field in [
        "request-1",
        "lease-1",
        "calendar",
        "belf-device-proof-v1",
        NONCE,
    ] {
        assert!(
            verify_device_proof(
                &f.signed(&PROOF.replace(field, "different")),
                &f.keys,
                &mut ctx
            )
            .is_err()
        );
    }
    let proof = f.signed(PROOF);
    verify_device_proof(&proof, &f.keys, &mut ctx).unwrap();
    assert_eq!(
        verify_device_proof(&proof, &f.keys, &mut ctx),
        Err(Error::Replay)
    );
}
#[test]
fn private_package_trust_is_short_lived_and_tenant_scoped() {
    let f = Fixture::new(Purpose::Organization, "belf-organization-trust-policy-v1");
    let c = TrustContext {
        organization: "org-1",
        issuer: "https://cloud.belf.uz",
        audience: "belf-package-installer",
    };
    let policy = verify_organization_trust_policy(&f.signed(POLICY), &f.keys, &c, NOW).unwrap();
    assert!(policy.allows_package_key("org-1", KID, NOW));
    assert!(!policy.allows_package_key("org-1", KID, NOW + 600));
    assert!(!policy.allows_package_key("org-2", KID, NOW));
    for invalid in [
        POLICY.replace("org-1", "org-2"),
        POLICY.replace("package-verification", "entitlement"),
        POLICY.replace("1797800600", "1797800901"),
    ] {
        assert!(verify_organization_trust_policy(&f.signed(&invalid), &f.keys, &c, NOW).is_err())
    }
}
#[test]
fn verified_package_borrows_exact_bytes_and_enforces_platform() {
    let f = Fixture::new(Purpose::Publisher, "belf-package-metadata-v1");
    let bytes = [42u8; 42];
    let mut value: Value = serde_json::from_str(PACKAGE).unwrap();
    value["packageDigest"] = json!(format!("sha256:{:x}", Sha256::digest(bytes)));
    let signed = f.signed(&value.to_string());
    let mut c = PackageContext {
        kind: "module",
        module: "calendar",
        version: &Version::new(0, 1, 0),
        profile: "desktop",
        os: "windows",
        architecture: "x64",
        client: &Version::new(1, 1, 0),
        core: &Version::new(1, 1, 0),
        publisher: "fixture",
        publisher_kid: KID,
    };
    let verified = verify_package_metadata(&signed, &bytes, &f.keys, &c).unwrap();
    assert!(std::ptr::eq(verified.bytes, bytes.as_slice()));
    assert_eq!(
        verify_package_metadata(&signed, &[43; 42], &f.keys, &c).unwrap_err(),
        Error::Artifact
    );
    c.architecture = "arm64";
    assert_eq!(
        verify_package_metadata(&signed, &bytes, &f.keys, &c).unwrap_err(),
        Error::Binding
    );
}

// Regenerate only when the wire contract changes. Signing keys are ephemeral:
// only the public point and signed inputs leave the process.
#[test]
fn shared_lease_vectors() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/security/v1/lease-vectors.json");
    if std::env::var("BELF_REGENERATE_LEASE_FIXTURES").as_deref() == Ok("1") {
        let f = Fixture::new(Purpose::Lease, "belf-entitlement-lease-v1");
        let mut cases = Vec::new();
        let mut add = |id: &str, compact: String, expected: &str| {
            cases.push(json!({"id":id,"compact":compact,"expected":expected}))
        };
        let h = f.header.to_string();
        add("valid", f.signed(LEASE), "Ok");
        for (id, from, to, expected) in [
            ("audience", "belf-native-module", "belf-browser", "Binding"),
            ("device", "device-1", "device-2", "Binding"),
            ("organization", "org-1", "org-2", "Binding"),
            ("module", "calendar", "missing", "Binding"),
            ("version", ">=0.1.0", ">=0.2.0", "Binding"),
            ("digest", "sha256:aaaa", "sha256:ffff", "Binding"),
            ("expired", "1797886400", "1797800000", "Time"),
            ("future", "1797800000", "1797800301", "Time"),
            ("grace", "86400", "259201", "Invalid"),
            (
                "duplicate",
                "\"schemaVersion\": 1",
                "\"schemaVersion\": 1, \"schemaVersion\": 1",
                "Invalid",
            ),
        ] {
            let changed = LEASE.replace(from, to);
            assert_ne!(changed, LEASE);
            add(id, f.signed(&changed), expected);
        }
        add(
            "wrong-key",
            f.sign(&h.replace(KID, "absent"), LEASE.as_bytes()),
            "Key",
        );
        add(
            "algorithm",
            f.sign(&h.replace("ES256", "none"), LEASE.as_bytes()),
            "Header",
        );
        add("utf8", f.sign(&h, &[0xff]), "Invalid");
        add(
            "critical",
            f.sign(
                &h.replacen('{', r#"{"crit":["unknown"],"#, 1),
                LEASE.as_bytes(),
            ),
            "Invalid",
        );
        let original = f.signed(LEASE);
        let (input, sig) = original.rsplit_once('.').unwrap();
        let mut altered = B64.decode(sig).unwrap();
        altered[0] ^= 1;
        add(
            "signature",
            format!("{input}.{}", B64.encode(altered)),
            "Signature",
        );
        let file = json!({"now":NOW,"version":"0.1.0","kid":KID,"sec1":B64.encode(f.signer.verifying_key().to_encoded_point(false).as_bytes()),"cases":cases});
        std::fs::write(&source, serde_json::to_string_pretty(&file).unwrap() + "\n").unwrap();
    }
    let file: Value = serde_json::from_slice(&std::fs::read(source).unwrap()).unwrap();
    let mut keys = KeySet::default();
    keys.insert(
        file["kid"].as_str().unwrap(),
        Purpose::Lease,
        &B64.decode(file["sec1"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    let version = Version::parse(file["version"].as_str().unwrap()).unwrap();
    let sample: Value = serde_json::from_str(LEASE).unwrap();
    let c = lease_context(
        &version,
        sample["deviceKeyThumbprint"].as_str().unwrap(),
        sample["modules"][0]["packageDigest"].as_str().unwrap(),
    );
    let mut seen = std::collections::HashSet::new();
    for case in file["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        assert!(seen.insert(id));
        let result = verify_entitlement_jws(
            case["compact"].as_str().unwrap(),
            &keys,
            &c,
            file["now"].as_u64().unwrap(),
        );
        let outcome = result.map_or_else(|e| format!("{e:?}"), |_| "Ok".to_owned());
        assert_eq!(case["expected"], outcome, "{id}");
    }
    assert_eq!(seen.len(), 16);
}
