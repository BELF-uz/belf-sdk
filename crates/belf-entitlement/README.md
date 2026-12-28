# BELF v1 verification contracts

This crate is a candidate for review. No production issuer, trust roots, device
enrollment, release authority or replay database is configured here.

## Host inputs

Provision an independent set of active SEC1 P-256 public keys from a trusted
source. Never load keys, expected identity, clock or policy from an artifact,
a token, a fixture directory or a URL in a protected header. Replace the set on
rotation or revocation. No automatic discovery or default keys are supplied.
Private keys used by tests are generated in memory and discarded.

Use the signed bytes as received. The v1 compact JWS has three unpadded
base64url segments and is limited to 65,536 bytes. The ES256 signature is
64 bytes in JOSE format with low S. All three protected header fields are
required. Only alg, kid and typ are accepted. Duplicate fields are invalid.

| Key purpose | Protected typ | Host checks before use |
| --- | --- | --- |
| Lease | belf-entitlement-lease-v1 | Resolve the trusted issuer, audience, device, assignment, organization, module version and artifact digest. Enforce the returned permissions and limits. |
| Device | belf-device-proof-v1 | Bind the enrolled kid to the verified lease thumbprint (SHA-256 of uncompressed SEC1 bytes, lowercase hex with a sha256: prefix). Issue a random challenge. Atomically consume the matching, unexpired nonce once across processes. |
| Publisher | belf-package-metadata-v1 | Pin publisher and key, platform, versions and profile. Give the installer the same immutable bytes returned by validation. Require separate Marketplace approval. |
| Organization | belf-organization-trust-policy-v1 | Resolve the organization and its active roots from trusted state. Check the allowed package key again at use time. This grants no module permissions. |

For local launches the signed device domain is also the literal
`belf-device-proof-v1` inside the payload. Enrollment uses a separate flow.
Use trusted epoch seconds. The host must detect clock rollback and stale
assignment versions. The verifier tolerates at most 300 seconds for future
issued-at and not-before claims. Expiration is exclusive with no extra grace.
The issuer must explicitly supply offlineGraceSeconds, normally 86,400,
at most 259,200. A trust policy is limited to 900 seconds. The absence of a
matching grant, a revoked key or a failed nonce transaction must stop use.

The signed metadata verifier accepts a byte slice to avoid reading from a
caller-controlled path twice. The host must open files under its approved
root without following symlinks and must not reopen them after verification.
A publisher signature alone cannot authorize installation from Marketplace.

## Reproduce

Run from the SDK root with Python and jsonschema 4.25.1 installed.

```sh
python3 scripts/test_security_schemas.py
cargo test --locked -p belf-entitlement -p belf-module-protocol
```

Payload examples under fixtures/security/v1 are synthetic. The lease corpus
includes the test public point, fixed clock, version, signed cases and expected
outcomes. The expected context is the unmodified entitlement-lease.json.
Regenerate only for an intentional wire change using
`BELF_REGENERATE_LEASE_FIXTURES=1 cargo test -p belf-entitlement shared_lease_vectors`.
Review changed outcomes in every binding. Never distribute fixture keys as
trusted configuration.
