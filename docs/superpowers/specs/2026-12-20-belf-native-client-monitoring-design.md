# BELF Native Client and Employee Monitoring Design

Date: 2026-12-20
Status: approved for implementation

## Intent

BELF gains a new, clean desktop client implemented in Rust as a small WebView
host. The existing C# client remains intact while its employee-monitoring
capabilities are copied into a separately versioned native module. The client
and module communicate through language-neutral Module Protocol v1, so neither
side is tied to C#, Rust, or an in-process ABI.

The installed application must run without Rust, Cargo, Node.js, or a .NET SDK
on the employee computer. Build toolchains exist only in CI and developer
environments. Platform WebView components remain operating-system runtime
dependencies: WebView2 on Windows, WKWebView on macOS, and WebKitGTK on Linux.

## Repository boundaries

- `belf-sdk` owns the protocol, reusable native-module host crates, schemas,
  CLI generation, packaging rules, and all architecture documentation.
- `belf-client/rust-client` owns the new WebView shell, local module inventory,
  narrow frontend bridge, module process supervision, and desktop installers.
- `belf-employee-monitoring` owns the canonical `employee-monitoring` module,
  its contracts, copied monitoring services, adapters, tests, and packaging.
- `belf-client/client` remains the working C# fallback. This milestone neither
  deletes nor rewrites monitoring code in that directory.
- `belf-saas` remains browser-first. It detects client capabilities and only
  marks `employee-monitoring` unavailable when a compatible installed client is
  absent; the rest of BELF continues to work in a normal browser.

## Stable identity

The new module ID is `employee-monitoring`. It is used for the directory,
manifest, contract commands, events, permissions, errors, storage, executable,
and package names. The existing `proctoring` name is a legacy client alias and
must not become a second module identity or appear in new persisted data.

## Runtime architecture

```text
BELF SaaS in WebView
        |
        | narrow, allowlisted client bridge
        v
Rust client core ---- generated registry / installed package inventory
        |
        | Module Protocol v1, newline-delimited JSON over stdio
        v
employee-monitoring native process (C# NativeAOT/self-contained)
        |
        +---- OS capture and monitoring APIs
```

The Rust client never switches on module names. It loads the generated registry
and installed package metadata, validates compatibility, resolves a safe
entrypoint beneath the module version directory, and launches the declared
native runtime out of process.

Each module owns its failures. A missing, disabled, incompatible, or crashing
monitoring module cannot prevent the WebView client from opening. The client
reports structured availability and health to the frontend.

## SDK runtime crates

The build-time `belf-sdk` crate is intentionally broad. The desktop client
must not link scaffolding, ZIP, template, or CLI dependencies, so two focused
runtime crates are added:

- `belf-module-protocol` owns the v1 envelope, message kinds, safe identity
  validation, newline framing, maximum-frame enforcement, and structured
  protocol errors.
- `belf-module-host` owns registry loading, semantic compatibility checks, safe
  installed-path resolution, child-process lifecycle, command/result
  correlation, event delivery, timeout handling, stderr capture, and shutdown.

The existing `belf-sdk` public protocol types re-export or convert to the new
crate so current CLI consumers remain source compatible. The JSON schemas stay
the normative wire-format sources.

## Wire behavior

Standard input and output carry UTF-8 JSON envelopes, one envelope per line.
Standard output is protocol-only; diagnostics go to standard error. Frames
larger than the configured limit, malformed JSON, wrong module IDs, unsupported
protocol versions, duplicate message IDs, and unexpected response kinds close
the module session with a structured host error.

Commands and events require idempotency keys. A result or error correlates to a
command through its message ID. Events remain ID-only. Monitoring content is
kept in module-owned storage and announced using an opaque observation or
artifact ID; a typed command retrieves or acknowledges it. This preserves the
cross-module event rule without putting screenshots or personal data into the
event bus.

## Clean Rust client

The new client lives entirely under `rust-client/` and contains:

- a headless `belf-client-core` crate with configuration, origin rules,
  registry/inventory loading, capability projection, and module lifecycle;
- a Tauri 2 shell with a local vanilla HTML bootstrap and no JavaScript build
  toolchain;
- a minimal versioned bridge containing only client information, module list,
  module health, and declared command invocation;
- installer configuration and CI builds for Windows, macOS, and Linux.

The window may navigate only to the configured BELF origin and approved local
Tauri assets. Popups and unexpected origins are rejected. Remote content never
receives a generic filesystem, shell, process, or unrestricted network API.
Every bridge request rechecks organization context, module enabled state,
declared capability/command, and request limits before reaching a module.

The Windows installer uses Tauri's WebView2 installation support. The offline
installer mode is the release default so the installed application does not
need to download WebView2 during setup. macOS uses the system WKWebView. Linux
packages declare WebKitGTK as a package dependency. None of these choices
requires Rust on the target computer.

## Employee monitoring module

`belf-employee-monitoring` is created from the SDK native C# preset. Source is
copied from the current C# client in migration slices; the original files stay
where they are until a later, separately approved cutover.

The module keeps business and platform logic behind local interfaces:

- `services/` contains framework-independent monitoring orchestration and
  domain behavior;
- `adapters/platform/` contains Windows, macOS, and Linux capture APIs;
- `adapters/protocol/` translates Module Protocol messages to service calls;
- `contracts/generated/` is generated by the SDK and never manually edited;
- `storage/` owns the local encrypted queue and opaque artifacts.

The existing `DataTransmissionService` is not copied as a new monolith because
it combines transport, persistence, authentication, and monitoring policy.
Its monitoring behavior is copied behind an `IEmployeeMonitoringSink`; the
protocol adapter becomes the new sink while the old client service remains
unchanged. This is the only deliberate structural seam in the initial copy.

The module first delivers system/activity observation, screenshot capture, and
work tracking. Browser activity, reporting, policy refresh, stability, and live
view follow through the same ports without changing the protocol boundary.

## Installation and package trust

Modules are installed under an application-owned root:

```text
modules/<module-id>/versions/<version>/
modules/<module-id>/current.json
modules/<module-id>/disabled.json
```

The host rejects symlinks, traversal, absolute entrypoints, identity mismatch,
hash mismatch, unsupported protocol/core ranges, and executables not declared
by the registry. Package signatures are verified by the release/activation
layer before a version pointer changes. Disabling a module stops its process
but never deletes its data.

## Failure and lifecycle rules

- Startup and command timeouts are bounded and configurable within safe caps.
- The host drains stderr separately and limits retained diagnostic bytes.
- Unexpected exit marks only that module unhealthy and applies capped backoff.
- Client shutdown closes stdin, waits briefly, then terminates the child tree.
- Pending commands fail deterministically when the process exits.
- Module events are delivered idempotently and never treated as command results.
- The C# fallback remains available during shadow testing and rollback.

## Verification strategy

- Protocol tests cover valid frames, malformed JSON, size limits, wrong IDs,
  version mismatch, correlation, and ID-only events.
- Host tests use a deterministic fixture process to cover handshake, command,
  event, timeout, crash, stderr, safe paths, shutdown, and restart backoff.
- Client-core tests cover configured-origin normalization, navigation denial,
  registry compatibility, disabled modules, and bridge command allowlisting.
- Tauri smoke tests verify local bootstrap, configured navigation, and a packaged
  executable on each release platform.
- Monitoring tests use platform abstractions and fixed non-sensitive fixtures;
  NativeAOT/self-contained publish checks prove there is no target .NET SDK
  dependency.
- Release jobs inspect package contents and run them on images where Rust and
  Cargo are not installed.

## Migration and rollback

1. Ship SDK runtime crates without changing the old client.
2. Ship the Rust client in developer/shadow mode with a fixture module.
3. Ship `employee-monitoring` beside the old C# monitoring implementation.
4. Compare health and non-sensitive parity metrics while the old path remains
   authoritative.
5. Enable the new module per organization/device cohort.
6. Remove the duplicated old path only in a later migration after rollback and
   data-retention requirements are proven.

Rollback selects the previous module version or disables the module. It never
requires rolling back the browser product or deleting employee data.

## Delivery boundary

This milestone is complete when the runtime crates are tested, `rust-client/`
builds as a WebView shell and produces installer configurations, the standalone
`employee-monitoring` module compiles and speaks Module Protocol v1, copied
monitoring slices remain present in the old C# client, and repository CI checks
the cross-repository contract. Production cohort enablement is a later release
decision and is not performed by this implementation.
