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

1. Load registry schema version 1 and select a `native-sidecar` with a `child-process` lifecycle and `stdio` transport.
2. Verify the immutable module ID, semantic module version, protocol version,
   core version range, client version range, and all registry paths.
3. Resolve `modules/<id>/current.json` and require its ID/version to match the
   registry entry.
4. Resolve `versions/<version>/module.json` and require the same identity.
5. Reject a disabled marker, symlink, absolute path, traversal component,
   missing executable, or canonical path outside the version directory.
6. Spawn the declared executable with `--stdio` and private piped standard
   input, output, and error streams.
7. Require one valid `health` envelope named `ready` before the startup timeout.
8. Dispatch commands serially, correlate exactly one `result` or `error` by
   message ID and name, and queue valid ID-only events independently.
9. On shutdown, close standard input, wait for the configured grace period,
   then terminate a process that did not exit.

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

Results and errors reuse the command `messageId` and `name`. A second terminal
response for a completed ID is a protocol violation. Events have independent
message and idempotency IDs and remain queued while the host waits for a result.

## Limits and failure behavior

`HostLimits` defines:

- maximum frame bytes;
- startup health timeout;
- command timeout;
- graceful shutdown timeout;
- retained standard-error bytes.

Standard error is always drained so a noisy module cannot deadlock on a full
pipe. Only the configured prefix is retained; `ModuleDiagnostics.truncated`
reports omitted bytes. Payloads are not copied into logs by this crate.

A startup timeout, malformed output, wrong module identity, unexpected command,
or response-correlation failure rejects the session. A command timeout stops
the process because a later result would make the stream ambiguous. Unexpected
process exit reports its exit code when available. These failures affect only
that module; the calling client decides how to render availability and whether
to restart after backoff.

## Host integration

The typical client flow is:

```rust,no_run
use std::path::Path;
use semver::Version;
use belf_module_host::{HostLimits, InstalledModule, ModuleProcess, RuntimeRegistry};

let core = Version::parse("1.4.0")?;
let registry = RuntimeRegistry::load(Path::new("registry.json"), &core)?;

for descriptor in registry.modules {
    let installed = InstalledModule::resolve(Path::new("modules"), &descriptor)?;
    let process = ModuleProcess::spawn(installed, HostLimits::default())?;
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

- accept `--stdio` and emit a valid `ready` health message;
- reserve standard output for protocol frames and use standard error for logs;
- read until EOF and exit promptly after the host closes standard input;
- validate commands against its generated contract before service execution;
- return one terminal result/error with the request message ID and name;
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
