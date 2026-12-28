# Native module runtime

The runtime crates host privileged BELF modules without linking the SDK CLI,
template engine, YAML parser, or package builder into an installed client.
They implement the Rust side of the language-neutral boundary; a module may be
written in C#, Rust, Go, or any runtime that can exchange Module Protocol v1
frames over standard input and output.

Use this runtime for reviewed native modules that need operating-system access.
Browser and backend runtimes remain in the generated registry but are ignored
by this native projection, so one unavailable desktop module cannot prevent the
base BELF WebView or browser product from opening.

## Crates

`belf-module-protocol` contains:

- `ProtocolEnvelope` and `MessageKind` wire types;
- canonical module-ID and opaque-ID validation;
- protocol version, timestamp, idempotency, name, and ID-only-event checks;
- `FrameReader` and `write_frame` for bounded newline-delimited JSON.

`belf-module-host` contains:

- `RuntimeRegistry` for a client-safe projection of the generated registry;
- `InstalledModule` for pointer, marker, path, and executable validation;
- `ModuleProcess` for health handshake, commands, results, errors, events,
  diagnostics, timeout, crash, and shutdown handling.

The broader `belf-sdk` crate keeps its existing contract-aware envelope and
re-exports runtime framing types. It remains appropriate for CLI/build tooling;
an endpoint client should depend directly on the two small runtime crates.

## Host lifecycle

For every enabled native registry entry, the host follows this sequence:

1. Load registry schema version 1 or 2 and project only modules the client
   starts as a child process: `runtime.kind: native` in version 1, or the one
   `native-sidecar` profile with `stdio` transport in version 2, using its
   entrypoint for the current platform. Workers, SaaS services, web
   extensions, and sidecars without an executable for this platform are
   skipped.
2. Verify the immutable module ID, semantic module version, protocol version,
   core version range, client version range (`clientRequirements.version`),
   and all registry paths. A module outside the protocol, core, or client
   range is listed in `unavailable` instead of failing the registry.
3. Resolve `modules/<id>/current.json` and require its ID/version to match the
   registry entry.
4. Resolve `versions/<version>/module.json` and require the same identity.
5. Reject a disabled marker, symlink, absolute path, traversal component,
   missing executable, or canonical path outside the version directory.
6. Spawn the declared entrypoint with `--stdio`, a cleared environment, and
   private piped standard input, output, and error streams.
7. Require one valid `health` envelope named `ready` with `status: "ready"` or
   `status: "ok"` before the startup timeout.
8. Dispatch commands serially, correlate exactly one `result` or `error` by
   message ID (and, for a result, name), and queue valid ID-only events
   independently. Commands and events stay inside the session scope.
9. On shutdown, close standard input, wait for the configured grace period,
   then terminate a process that did not exit. Descendants the module started
   are stopped as well.

### Launchers

The host starts a compiled executable directly. Other entrypoints start
through their runtime, found on the inherited `PATH`:

| Entrypoint | Command |
| --- | --- |
| `.dll` | `dotnet <entrypoint> --stdio` |
| `.jar` | `java -jar <entrypoint> --stdio` |
| `.py` | `python3`, then `python`; on Windows `py -3`, then `python`, then `python3` |
| `.js`, `.mjs`, `.cjs` | `node <entrypoint> --stdio` |

A later candidate is tried only when the earlier program is not installed.
Only the entrypoint file is hash-checked; the runtime is whatever the endpoint
has installed. A module that must not depend on an installed runtime ships a
self-contained executable instead.

### Environment

The module process starts from an empty environment. `LaunchOptions` copies
only the variables named in `inherited_environment`, by default
`DEFAULT_INHERITED_ENVIRONMENT` (`PATH`, home and temporary directories,
locale, time zone, Windows system directories, `DOTNET_ROOT`, and
`JAVA_HOME`), and then sets the explicit pairs in `environment`. Host
credentials and session tokens in other variables never reach the module.

### Session scope

`ModuleProcess::spawn` takes a `SessionScope` with the organization and,
optionally, the device the session acts for. `invoke` rejects a command whose
`organizationId` or `deviceId` differs, with `ModuleHostError::OutOfScope`,
before writing it; the session stays usable. An event for another
organization, or one that names another device, is a module fault: it fails
the session. An event without `deviceId` is an organization-wide change and is
accepted.

### Process tree

On Unix the module leads its own process group. On Windows it runs in a Job
Object created with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. When the module
exits, the host stops the rest of its tree before collecting the exit status,
so a descendant that inherited the protocol pipes cannot keep the session
open. On Unix the unreaped leader keeps the group ID reserved, so the signal
cannot reach an unrelated process that reused it.

The current process host manages one process instance per `ModuleProcess`.
Restart policy, capped exponential backoff, a circuit breaker, OS sandboxing,
and organization/device enablement belong to the client-level `ModuleManager`.
They do not change the wire contract.

## Registry and installed layout

The registry is generated with `belf registry build`. This excerpt shows the fields used for native selection. The full SDK registry also contains dependencies, permissions, routes and other contract metadata.

```json
{
  "id": "employee-monitoring",
  "version": "0.1.0",
  "directory": "employee-monitoring",
  "manifest": "employee-monitoring/belf.module.yaml",
  "contract": "employee-monitoring/contracts/module.contract.json",
  "compatibility": {
    "core": ">=1.0.0, <2.0.0",
    "protocol": 1
  },
  "executionProfiles": [{
    "id": "desktop",
    "kind": "native-sidecar",
    "language": "csharp",
    "entrypoint": "bin/employee-monitoring",
    "lifecycle": "child-process",
    "transport": "stdio"
  }]
}
```

The activation or installer layer writes a versioned layout:

```text
modules/
└── employee-monitoring/
    ├── current.json
    ├── disabled.json              # optional; presence prevents startup
    └── versions/
        └── 0.1.0/
            ├── module.json
            └── bin/employee-monitoring
```

The manifest and registry keep the extension-neutral base path. On Windows the
installer stores and the host resolves the executable as
`bin/employee-monitoring.exe`; other platforms use the base path verbatim.
This keeps one stable module ID and contract while still following the native
Windows executable convention.

`current.json` uses `{ "moduleId": "employee-monitoring", "version":
"0.1.0" }`. `module.json` uses `{ "id": "employee-monitoring", "version":
"0.1.0" }`. Package signature and inventory-hash verification happens before
the activation layer changes `current.json`; `InstalledModule` then protects
the runtime path and identity again at every start.

## Stdio framing

Each standard-input or standard-output frame is one UTF-8 JSON envelope followed
by `\n`. A `\r\n` terminator is accepted when reading. Standard output contains
only protocol frames. Human diagnostics and crash information go to standard
error.

`FrameReader` never waits for an unbounded allocation. It stops once the frame
limit is exceeded and reports the observed lower bound. EOF before a newline,
invalid UTF-8, malformed JSON, and unknown envelope fields are errors. The
default limit is 1 MiB, but a product may select a smaller limit.

Results reuse the command `messageId` and `name`; errors reuse the
`messageId` and carry their own `<moduleId>.` error name. Both repeat the
command `organizationId` and `deviceId`. A second terminal response for a
completed ID is a protocol violation. Events have independent
message and idempotency IDs and remain queued while the host waits for a result.

## Limits and failure behavior

`HostLimits` defines:

- maximum frame bytes;
- startup health timeout;
- command timeout;
- graceful shutdown timeout;
- retained standard-error bytes;
- pending frames, queued events, tracked IDs, and frames read per poll.

Frames that arrive while no command is pending are drained before the next
command is written, so an orphan or duplicate response is caught first. The
drain reads up to the pending-frame bound plus the event-queue bound; only a
module that keeps writing past that is reported as `QueueOverflow`.

Standard error is always drained so a noisy module cannot deadlock on a full
pipe. Only the configured prefix is retained; `ModuleDiagnostics.truncated`
reports omitted bytes. Payloads are not copied into logs by this crate.

A startup timeout, malformed output, wrong module identity, unexpected command,
out-of-scope event, or response-correlation failure rejects the session. A
health report with a status other than `ready` or `ok` marks the session
`Unhealthy` and stops command dispatch until the module reports a healthy
status again. A command timeout stops
the process because a later result would make the stream ambiguous. Unexpected
process exit reports its exit code when available. These failures affect only
that module; the calling client decides how to render availability and whether
to restart after backoff.

## Host integration

The typical client flow is:

```rust,no_run
use std::path::Path;
use semver::Version;
use belf_module_host::{
    InstalledModule, LaunchOptions, ModuleProcess, RuntimeRegistry, SessionScope,
};

let core = Version::parse("1.4.0")?;
let client = Version::parse("1.2.0")?;
let registry = RuntimeRegistry::load(Path::new("registry.json"), &core, &client)?;

for descriptor in registry.modules {
    let installed = InstalledModule::resolve(Path::new("modules"), &descriptor)?;
    let scope = SessionScope::new("org_42", Some("device_17".to_owned()));
    let process = ModuleProcess::spawn(installed, scope, LaunchOptions::default())?;
    // Store `process` in the client ModuleManager; do not expose it directly
    // to remote WebView content.
    drop(process);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

Before `invoke`, the product host still performs organization access, module
enablement, permission/capability, and contract checks. The runtime crate
validates transport invariants and process identity; it is not an authorization
service or package-signature verifier.

## Module implementation requirements

A native module executable must:

- accept `--stdio` and emit a valid `ready` health message with
  `status: "ready"` before reading commands;
- omit absent optional envelope members instead of writing `null`;
- reserve standard output for protocol frames and use standard error for logs;
- read until EOF and exit promptly after the host closes standard input;
- validate commands against its generated contract before service execution;
- return one terminal result with the request message ID, name, organization,
  and device, or one error with the request message ID, organization, device,
  and its own error name;
- publish only ID-only, idempotent events;
- keep screenshots and other personal content in module-owned bounded storage,
  exposing opaque artifact IDs through typed commands;
- avoid requiring its language SDK on the endpoint by publishing a
  self-contained runtime artifact.

## Host smoke command

Release builds can exercise a compiled module through the same
`InstalledModule` and `ModuleProcess` path used by the Rust desktop client:

```bash
cargo run --manifest-path ../belf-sdk/Cargo.toml \
  -p belf-module-host --bin belf-module-smoke -- \
  ./bin/employee-monitoring employee-monitoring 0.1.0 \
  employee-monitoring.status '{}'
```

The command creates an isolated installed-module layout, verifies identity and
the executable hash, requires the `health`/`ready` handshake, sends one command
with organization and device context, validates result correlation, closes the
process, and removes the fixture. It is a build-time integration check; the
employee endpoint does not need Cargo or this helper.

See [Module Protocol v1](module-protocol-v1.md),
[Backend host integration](backend-host.md), and [Security model](security.md)
for the surrounding contract, authorization, and trust boundaries.

## Paid commands

Inside the module, verify the [lease and device proof](entitlement-leases.md#contracts-and-verification-order)
before collection or paid commands. Recheck expiry on long-lived sessions.
Stop new work on denial, preserve accepted customer data and give the host
the error category without the signed token.
