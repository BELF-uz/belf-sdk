# Backend host integration

The backend host consumes a generated registry and a small set of extension
interfaces. It does not compile a list of known module IDs into core logic. The
current SaaS backend (`belf-saas`) is an Express application in TypeScript that
runs inside a Cloudflare Worker; self-hosted installations run the same backend
on Node.js. BELF Client runs modules on the employee's computer.

## Extension interfaces

A host implementation normally provides interfaces equivalent to:

```text
ModuleRuntime
  start(descriptor, capabilities)
  health()
  stop(reason)

RouteExtension
  invoke(routeId, authorizedContext, validatedInput)

EventExtension
  publishAfterCommit(event)
  handle(event, idempotencyKey)

JobExtension
  invoke(jobId, organizationId, scheduledAt)

LifecycleExtension
  onEnable(organizationId)
  onDisable(organizationId)
  exportPersonalData(subjectId)
  deletePersonalData(subjectId)
```

These are conceptual application-host contracts. The SDK now ships generic Rust
`belf-module-protocol` and `belf-module-host` crates for registry validation and
native process supervision, but it does not choose a web framework, dependency
injection container, authorization service, scheduler, or database adapter.
Keep those product interfaces under a host namespace such as `core/extensions`
so core application services do not import module classes.

## Registry boot sequence

1. Read the generated registry as immutable deployment input.
2. Verify registry schema and generator compatibility.
3. Verify every module package, contract hash, and release trust policy.
4. Check module core and protocol compatibility.
5. Record optional installed-client requirements for frontend/capability
   negotiation; do not make them a prerequisite for the base host.
6. Resolve the dependency graph in its validated order.
7. Register routes, RPC metadata, event subscriptions, jobs, and lifecycle
   hooks through extension interfaces.
8. Start server-side runtime processes and require a healthy state before
   exposing routes.

Registry construction already rejects duplicates, missing dependencies,
version mismatches, and cycles. The host still rejects duplicate endpoint paths
or scheduler keys in the combined deployment.

## Route dispatch

For a manifest route, dispatch in this exact order:

1. authenticate the actor and resolve the requested organization;
2. verify actor membership and organization access;
3. verify the module is enabled for that organization;
4. verify the route permission;
5. validate input against the canonical command contract;
6. call the module adapter with an immutable authorized context;
7. validate or serialize the declared result contract.

Do not allow an adapter to accept a caller-supplied organization after the host
has resolved a different one. The organization in runtime messages comes from
authorized host context.

## Where each profile runs

A registry entry lists the module's execution profiles. Each host starts only
the kinds it supports and ignores the rest.

| Profile kind | SaaS | Self-hosted | Employee computer | Host needs |
| --- | --- | --- | --- | --- |
| `worker` | Cloudflare Workers for Platforms script | `workerd` next to the Node.js backend | — | Upload a packaged `.js` or `.mjs` bundle unchanged; wrap a `.wasm` entrypoint in the host's JavaScript shim. Bind only the capabilities the module was approved for. |
| `saas-service` | Cloudflare Containers, started from a Worker | Docker or another OCI runtime | — | BELF CI builds the image from the package's `dockerfile` and records its digest; the author never supplies an image. |
| `web-extension` | Sandboxed iframe | Sandboxed iframe | — | Assign an isolated origin on a registrable domain separate from the application, for example `https://<module>.<sandbox-domain>`. |
| `native-sidecar` | — | — | BELF Client child process or system service | Pick the executable from `platforms` by runtime identifier, or the shared `entrypoint`; see [native supervision](#native-runtime-supervision). |

Prefer `worker` for server code. A worker isolate starts in milliseconds,
costs nothing while idle and needs no redeploy of the host. Use
`saas-service` only when a worker cannot serve the module, for example
because it needs a long-running process, a native library or more memory than
an isolate allows. Every always-on container instance is a separate running
cost.

## SaaS host adoption

`belf-saas` already bundles its built-in TypeScript modules into the Worker. A
practical path for registry modules is:

- read the registry at build time and keep the current in-process modules
  unchanged;
- dispatch `worker` profiles to a Workers for Platforms namespace through one
  generic module route;
- use generated `contracts.ts` for command and event types at the boundary;
- keep authentication, Supabase/Postgres access, billing and organization
  resolution in the host and pass only authorized context to modules;
- mount `web-extension` UI in a sandboxed iframe on the isolated origin and
  validate every bridge message.

This avoids rewriting authentication, Supabase/Postgres integration, billing,
or operations before the module boundary has proved itself.

Employee monitoring is a good first extraction target because privileged system
access belongs outside the general SaaS process. Existing C# monitoring logic in
BELF Client can move into a native module behind generated contracts. The host grants only
the capabilities it needs and can restart or disable it independently.

The end-user installed client is a separate availability boundary from the
server host. Registry `clientRequirements` lets the backend and `belf-saas`
coordinate a versioned handshake. No compatible client means monitoring is
unavailable for that device; it does not take the core API or unrelated modules
offline.

## Rust host option

A future Rust core can consume the same registry and generated Rust contracts.
It can improve process supervision, resource limits, concurrency control, and
binary footprint. It should be evaluated after module extraction, with measured
requirements and parity tests against the existing hosts.

Avoid an in-process FFI boundary for every domain call. Module Protocol
over a supervised process boundary is easier to version, crash-isolate, audit,
and replace. Use in-process Rust only for reviewed components where latency
measurements justify the tighter coupling.

## Native runtime supervision

For a native child process using [stdio](execution-profiles.md), the host should follow these steps.

- resolve the exact packaged executable beneath the active version directory;
- start it with a minimal, allowlisted environment;
- reject disabled, mismatched, missing, traversing, or symlinked installations;
- create private piped stdio and start the executable with `--stdio`;
- authenticate or bind the channel to the spawned process;
- enforce message size, rate, timeout, and concurrency limits;
- require health readiness before dispatch;
- restart with bounded backoff and a circuit breaker;
- revoke capabilities immediately when the module is disabled;
- collect structured logs without default payload capture.

A process receives organization-scoped commands, never raw database credentials
unless its reviewed capability explicitly requires them.

`belf-module-host` implements identity/path checks, bounded framing, health,
serial command/result correlation, event queueing, stderr capture, timeout, and
shutdown. Product code remains responsible for authorization, package signature
verification, restart backoff/circuit breaking, OS sandbox policy, resource
quotas, and capability revocation. The exact lifecycle is documented in
[Native module runtime](native-module-runtime.md).

## Events, jobs, and transactions

The host outbox is the boundary for published events. A service writes domain
state and the outbox record in one transaction. Delivery begins after commit.
Consumers claim the idempotency key durably before side effects.

The scheduler enumerates enabled organizations for a job, applies concurrency
and retry policy, then invokes the declared adapter with organization context.
Disabling a module stops new dispatches but does not remove job or module data.

See [Events and jobs](events-and-jobs.md).

## Lifecycle and personal data

Enable and disable hooks must be retry-safe. `onDisable` stops runtime activity
and releases resources; it never truncates or deletes module data. Export and
deletion hooks are separate governed calls with subject identity, audit records,
and authorization.

The host serializes lifecycle transitions per organization and records module
ID, version, actor, reason, outcome, and correlation ID.

## Observability

Use stable dimensions:

- module ID and version;
- organization ID in access-controlled telemetry;
- command, route, event, or job ID;
- message and idempotency IDs;
- duration, retry count, and outcome;
- runtime restart and health state.

Do not use arbitrary payload values as labels. Redact personal data and secrets
from logs. Propagate correlation context through the protocol envelope or
transport metadata without changing domain payloads.

## Deployment gates

Before a registry reaches production, the host pipeline should run strict SDK
checks, module tests, database integration tests, package hash verification,
malware and dependency scans, compatibility tests, and release signing. The SDK
package itself is unsigned; signing belongs to the controlled publishing
service described in [Packaging and publishing](packaging-and-publishing.md).
