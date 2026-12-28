# Security model

BELF modules are extensibility units, not implicit trust units. A manifest
describes requested integration points; the host decides whether a reviewed,
compatible, enabled module receives them. The same rules apply to first-party
code so later third-party support does not require a second architecture.

For commercial access see [entitlement leases](entitlement-leases.md). For private reports use [SECURITY.md](../SECURITY.md).

## Trust boundaries

The principal boundaries are:

- **Actor to host:** authenticate the user and authorize organization access.
- **Frontend module to `belf-saas`:** expose versioned capabilities, not global
  browser or native objects.
- **Backend adapter to service:** pass validated input and immutable authorized
  context.
- **Module to module:** expose canonical contracts and ID-only events only.
- **Module to database:** allow module-owned objects and reviewed core helpers.
- **Host to native runtime:** use an authenticated, bounded Module Protocol
  channel and process supervision.
- **Build to deployment:** verify deterministic artifacts, hashes, scans, and a
  release signature added by the publishing system.
- **Browser to installed client:** use an authenticated capability handshake;
  absence of the client disables only modules that declare it as required.

## Authorization chain

Every protected entry follows one chain:

1. resolve the organization from authenticated host context;
2. verify membership and organization access;
3. verify that the module is enabled;
4. verify the declared permission;
5. validate the command or request contract;
6. invoke the service with the authorized context.

The order prevents information leakage. For example, contract errors must not
reveal a disabled module to an actor who cannot access the organization.
Frontend visibility, route registration, and installed-client presence are not
substitutes for backend authorization.

## Module isolation

A module imports another module only through generated contracts and only after
declaring `dependsOn`. Direct imports of services or adapters and cross-module
SQL joins or foreign keys fail validation. This prevents implementation details
and database deployment order from becoming a hidden API.

Events copy identifiers rather than entity data. The receiving module performs
an authorized read when it needs current content. This reduces personal-data
duplication and prevents a past event from becoming an indefinite data copy.

## Native and installed-client modules

Privileged functions such as employee activity collection, screen capture, or
system-event observation belong in a native module, not in the browser-only
BELF core. The module declares `clientRequirements` with a semantic client
version and namespaced capabilities.

If `required: true` and no compatible installed client is connected, the host
renders a module-scoped installation or upgrade state. The rest of BELF remains
fully usable in the browser. The host never hardcodes the monitoring module ID;
it evaluates registry metadata for every module.

A connected client proves its version and capabilities through an authenticated
handshake. The host grants only declared capabilities, binds requests to the
signed-in organization and device, and applies rate, size, timeout, and consent
policy. A web page must not receive raw native bridge access.

Run native modules with the least operating-system privileges possible. Use a
separate process identity or sandbox, explicit file and device access, bounded
resource use, signed updates, and revocation. Treat screenshots, application
titles, URLs, keystrokes, and system activity as sensitive personal data.

The Rust native host performs defense-in-depth checks after package activation:
registry/core/protocol compatibility, pointer and marker identity, canonical
entrypoint containment, no symlink/traversal, bounded frames and stderr,
readiness timeout, exact module ID, and one correlated terminal response. A
command timeout terminates the session so a late result cannot be mistaken for
a later request. See [Native module runtime](native-module-runtime.md).

Those runtime checks do not authenticate a publisher. The activation layer must
verify the package signature and inventory before changing the active version
pointer. The runtime starts each module from a cleared environment
with an allowlist of variables, and binds the session to one organization and
device. Product code must still choose any additional variables and the OS
sandbox appropriate to each declared capability; the generic runtime cannot
infer a module's required device or storage permissions.

## Frontend isolation

First-party modules receive independent lazy-load and error boundaries.
Third-party modules run on an isolated origin in a sandboxed iframe. A bridge
validates origin, module ID, protocol version, capability, schema, payload size,
and correlation ID.

Module code uses `frontend/api.js`; direct network, Supabase, WebSocket, or
native bridge access is rejected. A Content Security Policy and dependency
policy in `belf-saas` provide additional defense.

## Database controls

Enable RLS for module tables in exposed schemas. Revoke broad defaults, grant
explicit operations, and create policies for each operation. Update policies
use both `USING` and `WITH CHECK`. RPC functions use `SECURITY INVOKER`, a safe
search path, explicit core access checks, and revoked `PUBLIC` execution.

Every policy and RPC has negative tests for a foreign organization, missing
permission, and disabled module. Static SDK checks do not replace execution
against Postgres with production-equivalent roles.

## Event and job controls

Events publish through an outbox after commit. Commands and events require
idempotency keys; consumers persist claims before side effects. Apply bounded
retries, dead-letter handling, concurrency controls, and payload size limits.

The scheduler resolves organization and enablement before every job. A disabled
module receives no new jobs or event deliveries, but its data and idempotency
history remain intact.

## Personal data

Declare data categories, fields, exportability, and erasability in the
manifest. Export and deletion hooks run through audited, authorized workflows.
Module disablement is not erasure.

Collect only data needed for the stated module function. Define retention,
access, employee notice/consent where applicable, regional policy, and incident
handling before enabling monitoring. Avoid logging payloads; use IDs and
redacted diagnostics.

## Package and supply chain

Packaging runs strict validation, rejects symlinks and path escapes, sorts ZIP
entries, fixes metadata, and includes `SHA256SUMS`. Generated bindings have
source hashes. These controls prove reproducibility and detect modification;
they do not establish publisher identity.

A controlled publishing service should verify source provenance, run tests and
scans, produce or reproduce the package, sign release metadata, record the
approved module ID/version/hash, and distribute through an authenticated
channel. Runtime hosts verify that signature and hash before loading.

Never commit private keys, tokens, database service credentials, or production
configuration to a module. Inject short-lived secrets through a host capability
or deployment secret store. The scaffold does not ask for or create signing
keys.

## Validation coverage

`belf module check` detects structural errors, unsafe IDs, forbidden imports,
foreign SQL relations, incorrect authorization metadata, unsafe events,
destructive migrations, incomplete personal-data hooks, direct frontend
network access, locale mismatch, CSS leakage, missing tests, and modified
generated output.

Validation is not a sandbox and does not prove business correctness. Code
review, runtime isolation, dependency scanning, database execution, penetration
testing, and operational monitoring remain necessary.

## Incident response

The host must be able to disable one module per organization or deployment,
stop its runtime, pause deliveries, revoke client capabilities, and preserve
evidence without taking down unrelated BELF functions. Record package hash,
module version, client version, affected organizations, runtime health, and
relevant message IDs. Recovery uses a reviewed forward fix and controlled
replay, not deletion of audit or idempotency records.

## Release trust

Separate lease, device, publisher, BELF review and organization keys.
Apply [channel policy](packaging-and-publishing.md#promotion-inputs) before
installation. Never accept test vectors as trust roots. Deny access on
[verification errors](entitlement-leases.md#contracts-and-verification-order)
without logging tokens, proofs or customer data.
