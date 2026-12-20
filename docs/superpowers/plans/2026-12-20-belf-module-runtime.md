# BELF Module Runtime Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add small reusable Rust crates that let a desktop host validate Module Protocol v1, load a generated registry, and supervise native module processes without linking the SDK CLI toolchain.

**Architecture:** `belf-module-protocol` owns wire types and bounded newline framing. `belf-module-host` consumes those types, validates generated registry/install metadata, resolves entrypoints below a trusted module root, and supervises one out-of-process module. Existing `belf-sdk` re-exports compatible protocol types.

**Tech Stack:** Rust 2024, serde/serde_json, semver, thiserror, standard-library process/thread/channel primitives.

**Spec:** `docs/superpowers/specs/2026-12-20-belf-native-client-monitoring-design.md`

## Global Constraints

- Preserve all existing CLI and `belf-sdk` behavior and public imports.
- Runtime crates must not depend on clap, ZIP, templates, YAML, or SDK generators.
- Stdout is protocol-only newline-delimited JSON; stderr is diagnostic-only.
- Reject oversized frames, unsafe identities/paths, wrong module IDs, and incompatible protocol/core versions before execution.
- No module-ID-specific branches.

## Review Focus

- Partial reads, EOF without newline, invalid UTF-8, oversized frames, duplicate response IDs, process exit, and timeout races.
- Symlink and traversal escapes between registry entrypoint and installed module root.
- Child cleanup and pending-command completion on every error path.

---

### Task 1: Extract the runtime protocol crate

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/belf-module-protocol/Cargo.toml`
- Create: `crates/belf-module-protocol/src/lib.rs`
- Create: `crates/belf-module-protocol/src/envelope.rs`
- Create: `crates/belf-module-protocol/src/framing.rs`
- Create: `crates/belf-module-protocol/tests/envelope.rs`
- Create: `crates/belf-module-protocol/tests/framing.rs`
- Modify: `crates/belf-sdk/Cargo.toml`
- Modify: `crates/belf-sdk/src/protocol.rs`
- Modify: `crates/belf-sdk/src/lib.rs`

**Interfaces:**
- Produces: `MessageKind`, `ProtocolEnvelope`, `ProtocolViolation`, `FrameReader<R>`, `write_frame(W, envelope, limit)`.
- Preserves: `belf_sdk::{MessageKind, ProtocolEnvelope}`.

- [ ] Write failing tests for v1 validation, ID-only events, safe IDs, malformed JSON, invalid UTF-8, EOF, and the 1 MiB frame boundary.
- [ ] Run `cargo test -p belf-module-protocol` and verify the new package/tests fail to compile.
- [ ] Implement the crate and adapt `belf-sdk` through re-exports/conversions without changing the schemas.
- [ ] Run `cargo test -p belf-module-protocol && cargo test -p belf-sdk --test contracts` and verify all pass.
- [ ] Commit with message `feat(runtime): extract module protocol crate`.

### Task 2: Load registries and resolve safe native entrypoints

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/belf-module-host/Cargo.toml`
- Create: `crates/belf-module-host/src/lib.rs`
- Create: `crates/belf-module-host/src/registry.rs`
- Create: `crates/belf-module-host/src/install.rs`
- Create: `crates/belf-module-host/tests/registry.rs`
- Create: `crates/belf-module-host/tests/install.rs`

**Interfaces:**
- Produces: `RuntimeRegistry::load(path, core_version)`, `RuntimeModule`, `InstalledModule::resolve(modules_root, registry_module)`.
- Consumes: generated registry schema version 1 and `runtime.kind == "native"`.

- [ ] Write failing tests for sorted valid registry data, unsupported schema/protocol/core ranges, disabled modules, pointer/identity mismatch, absolute/traversal entrypoints, and symlink escapes.
- [ ] Run focused tests and verify expected failures.
- [ ] Implement minimal runtime-only registry types and safe canonical path resolution.
- [ ] Run `cargo test -p belf-module-host --test registry --test install` and verify all pass.
- [ ] Commit with message `feat(runtime): validate installed native modules`.

### Task 3: Supervise a native module process

**Files:**
- Create: `crates/belf-module-host/src/process.rs`
- Create: `crates/belf-module-host/src/error.rs`
- Create: `crates/belf-module-host/src/bin/belf-module-fixture.rs`
- Create: `crates/belf-module-host/tests/process.rs`
- Modify: `crates/belf-module-host/Cargo.toml`
- Modify: `crates/belf-module-host/src/lib.rs`

**Interfaces:**
- Produces: `ModuleProcess::spawn(InstalledModule, HostLimits)`, `invoke(envelope)`, `events()`, `health()`, `shutdown()`.
- Guarantees: one correlated terminal result per command; bounded frame, timeout, stderr, and shutdown behavior.

- [ ] Add a deterministic fixture executable and failing tests for handshake, result correlation, unsolicited ID-only event, wrong module ID, timeout, crash, stderr truncation, and graceful/forced shutdown.
- [ ] Run `cargo test -p belf-module-host --test process` and verify failures.
- [ ] Implement reader/stderr threads, pending response channels, lifecycle state, and cleanup.
- [ ] Run focused tests repeatedly three times to expose races, then run the full host suite.
- [ ] Commit with message `feat(runtime): supervise native module processes`.

### Task 4: Document and verify the runtime surface

**Files:**
- Create: `docs/native-module-runtime.md`
- Modify: `docs/README.md`
- Modify: `docs/module-protocol-v1.md`
- Modify: `docs/backend-host.md`
- Modify: `docs/security.md`
- Modify: `crates/belf-sdk/tests/docs.rs`

**Interfaces:**
- Produces: public runtime lifecycle, framing, security, and integration documentation linked from the documentation index.

- [ ] Extend the docs test first so the new runtime guide and required headings are missing.
- [ ] Run `cargo test -p belf-sdk --test docs` and verify failure.
- [ ] Write the complete runtime guide and align existing protocol/host/security guides.
- [ ] Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`.
- [ ] Commit with message `docs(runtime): define native module host lifecycle`.

## Completion checks

- [ ] `cargo tree -p belf-module-protocol` and `cargo tree -p belf-module-host` contain no CLI, ZIP, template, or YAML dependencies.
- [ ] Existing SDK public protocol imports compile unchanged.
- [ ] All workspace tests pass from a clean checkout.
