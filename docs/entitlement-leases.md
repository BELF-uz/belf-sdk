# Entitlement leases

## Integration status

This SDK revision describes module capabilities and execution profiles.
The [Rust verifier](../crates/belf-entitlement/README.md) is available for contract testing.
Production signing keys and enrollment are not configured.
There is no lease issuance or activation step in the Calendar walkthrough.

## Host responsibilities

1. Resolve the signed-in organization from host context.
2. Check access to the organization and whether the module is licensed
   and enabled there.
3. Check the actor or service permission and the operation policy.
4. Validate the request contract before invoking the service.

An installation, a registry entry and a successful package checksum each
answer a different question. None of them grants paid access. Keep plans,
prices, billing-provider identifiers and subscription state outside the
manifest. A missing compatible client should affect only the features that
require it. See the [security model](security.md).

## Contracts and verification order

| Signed payload | Consumer |
| --- | --- |
| [Lease](../protocol/entitlement-lease-v1.schema.json) | Rust verify_entitlement_jws or the [C#, Node and Go APIs](../bindings/README.md) |
| [Proof](../protocol/device-proof-v1.schema.json) | Rust verify_device_proof plus the host nonce store |
| [Package](../protocol/package-metadata-v1.schema.json) | [Release verification](packaging-and-publishing.md#promotion-inputs) |
| [Organization policy](../protocol/organization-trust-policy-v1.schema.json) | Enterprise installer only |

Check the exact compact JWS with an active role-specific key. Reject
unexpected headers, duplicate JSON fields, invalid UTF-8 and padded base64url.
Only ES256 with a low-S 64-byte JOSE signature is accepted. See
[protected types and key provisioning](../crates/belf-entitlement/README.md).
A schema alone cannot authenticate the payload.

1. Resolve issuer, audience, organization, enrollment, principal kind and ID,
   assignment version, module ID, installed SemVer and package digest locally.
2. Verify the lease before exposing permissions or limits. Use trusted integer
   Unix seconds. Future iat and nbf tolerate at most 300 seconds. Require
   offlineGraceSeconds explicitly, normally 86400, between 1 and 259200.
   It bounds exp minus iat. Stop at exp even during an outage.
3. For native use, require an enrolled device proof over the host challenge,
   request ID, lease jti, module, version and digest. Check the enrolled key
   thumbprint and consume the unexpired nonce once, atomically. Deny on
   storage failure. Recheck authorization on the server for paid operations.

| Result | Action |
| --- | --- |
| `Ok` | Apply only the selected permissions and limits until expiry. |
| `Invalid` | Reject malformed encodings, invalid ranges or claims. |
| `Header` | Reject an unsupported algorithm or token type. |
| `Key` | Refresh trusted active keys independently of the token. |
| `Signature` | Reject the signature and discard the payload. |
| `Time` | Check the trusted clock and obtain a fresh grant. |
| `Binding` | Reconcile target, enrollment, principal and installed version. |
| `Replay` | Reject device proof and issue a new challenge. |
| `Artifact` | Reject package bytes and keep the last verified installation. |

## Conformance handoff

Candidate SDK commit `8a0393d1f5ecf9bd262be1bf592619e6fb07852b31764cc7fb1d06022284b55f`
contains the implementations and all nine inputs. This documentation revision
adds the [checksum list](../fixtures/security/v1.sha256). Pin its SHA-256
`b2488ee1fb5aff4b59c07a832a5603960ad5796587149be6f68d53c7b62505a1`
independently in consumers. The list uses sorted relative paths, two spaces
after each lowercase SHA-256 and LF endings. Verify its own digest first,
then check the inputs in a clean checkout. A regenerated signature changes
the pin even if the expected result is unchanged.

From this documentation revision with Rust stable, Python with jsonschema
4.25.1, Node 24, Go with cgo, .NET 10, a C compiler and Java 21:

```sh
shasum -a 256 fixtures/security/v1.sha256
shasum -a 256 -c fixtures/security/v1.sha256
python3 scripts/test_security_schemas.py
npm ci --ignore-scripts --prefix bindings/typescript/entitlements
node scripts/check-security-vectors.mjs
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
git diff --check
```

Record the checkout, tools and outcomes before promotion. The release gate
checks all 16 lease vectors per binding and rejects incomplete output.
It does not issue keys, approve a release or exercise a production tenant.
