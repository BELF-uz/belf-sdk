# Lease verification bindings

C# (.NET 10), TypeScript (Node 24) and Go (cgo) call the same Rust
verification library in process. These are native host bindings, including
server-side Node, not browser code. Build and distribute the library with
the calling application for the target OS/CPU. Keep it in a trusted location.

From the repository root with a C compiler, Go >= 1.23 and all SDKs installed:

    npm ci --ignore-scripts --prefix bindings/typescript/entitlements
    node scripts/check-security-vectors.mjs

The runner builds the native library, type-checks TS and requires each test
process to report every fixture ID exactly once. For release builds use
`cargo build --locked --release -p belf-entitlement-ffi`. Configure
BELF_ENTITLEMENT_LIBRARY to the absolute path of the resulting dynamic
library for Node/.NET. For Go set CGO_LDFLAGS to -L followed by its directory
and configure the OS dynamic loader at runtime.

Call EntitlementVerifier.Verify, verifyEntitlementLease or VerifyEntitlementLease
with the compact JWS and trusted local context. See the three tests for complete
examples. Supply a currently active lease key ID and base64url uncompressed
SEC1 public point, current Unix seconds, installed module version/digest and
enrollment data from the host. Never populate context from unverified claims.
Only Ok grants access. Invalid, Header, Key, Signature, Time and Binding return
no claims. Treat runtime load failures as denial. Recheck expiry before use.
The fixture key is for testing only. Device proof and server authorization
remain separate checks.
