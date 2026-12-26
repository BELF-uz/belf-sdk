# BELF Rust WebView Client Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Create `belf-client/rust-client/`, a clean Rust/Tauri WebView client that opens BELF, exposes only SDK-declared native capabilities, and packages into installers that require no Rust toolchain on employee computers.

**Architecture:** A headless core owns configuration, navigation policy, installed module state, and the frontend bridge. A very small Tauri 2 binary owns the window and delegates to the core. Native modules are hosted out of process through `belf-module-host`.

**Tech Stack:** Rust 2024, Tauri 2, serde/serde_json, url, `belf-module-host`, vanilla HTML/JavaScript, GitHub Actions.

**Spec:** `../belf-sdk/docs/superpowers/specs/2026-12-20-belf-native-client-monitoring-design.md`

## Global Constraints

- Add everything under `rust-client/`; do not delete or modify monitoring behavior under the existing `client/` C# tree.
- Runtime installations must not require Rust, Cargo, Node.js, or a .NET SDK.
- Permit only the configured BELF origin and local bundled assets.
- Expose no generic shell, filesystem, process, or unrestricted network bridge.
- Discover modules only from SDK registry/install metadata, never a hard-coded name list.
- A module failure must not stop the WebView from opening.

## Review Focus

- URL normalization tricks, credentials in URLs, wildcard hosts, redirects, popups, and iframe/native bridge exposure.
- Arbitrary command invocation, oversized payloads, disabled/incompatible modules, stale process state, and secret leakage.
- Installer contents and platform runtime assumptions.

---

### Task 1: Create and test the headless client core

**Files:**
- Create: `rust-client/Cargo.toml`
- Create: `rust-client/rust-toolchain.toml`
- Create: `rust-client/.gitignore`
- Create: `rust-client/crates/belf-client-core/Cargo.toml`
- Create: `rust-client/crates/belf-client-core/src/lib.rs`
- Create: `rust-client/crates/belf-client-core/src/config.rs`
- Create: `rust-client/crates/belf-client-core/src/navigation.rs`
- Create: `rust-client/crates/belf-client-core/src/modules.rs`
- Create: `rust-client/crates/belf-client-core/src/bridge.rs`
- Create: `rust-client/crates/belf-client-core/tests/config.rs`
- Create: `rust-client/crates/belf-client-core/tests/navigation.rs`
- Create: `rust-client/crates/belf-client-core/tests/bridge.rs`

**Interfaces:**
- Produces: `ClientConfig::load`, `NavigationPolicy::allows`, `ModuleManager`, `BridgeRequest`, `BridgeResponse`, `ClientBridge::handle`.
- Consumes: `belf-module-host` runtime registry and installed module abstractions.

- [ ] Write failing tests for HTTPS origin normalization, rejected credentials/fragments/wildcards, same-origin navigation, denied foreign schemes/origins, module listing, command allowlisting, payload limits, disabled modules, and redacted errors.
- [ ] Run `cargo test -p belf-client-core` and verify the package/tests initially fail.
- [ ] Implement the headless core with dependency-injected module transport.
- [ ] Run the focused core tests and verify all pass.
- [ ] Commit with message `feat(client): add secure headless rust core`.

### Task 2: Add the Tauri WebView shell

**Files:**
- Create: `rust-client/apps/belf-desktop/Cargo.toml`
- Create: `rust-client/apps/belf-desktop/build.rs`
- Create: `rust-client/apps/belf-desktop/src/main.rs`
- Create: `rust-client/apps/belf-desktop/src-tauri/tauri.conf.json`
- Create: `rust-client/apps/belf-desktop/src-tauri/capabilities/main.json`
- Create: `rust-client/apps/belf-desktop/assets/index.html`
- Create: `rust-client/apps/belf-desktop/assets/bootstrap.js`
- Create: `rust-client/apps/belf-desktop/assets/styles.css`
- Create: `rust-client/apps/belf-desktop/tests/shell_contract.rs`
- Modify: `rust-client/Cargo.toml`

**Interfaces:**
- Produces: desktop binary `belf-desktop`; commands `client_info`, `module_list`, `module_health`, `module_invoke`.
- Consumes: validated `ClientConfig`, `NavigationPolicy`, and `ClientBridge` only.

- [ ] Write a failing shell-contract test that checks the exact four-command surface, absence of dangerous Tauri permissions, local bootstrap asset references, and offline WebView2 installer mode.
- [ ] Run the shell-contract test and verify failure.
- [ ] Implement the Tauri shell, navigation guard, panic/error boundary, and local bootstrap without a Node build step.
- [ ] Run core/shell tests and `cargo check -p belf-desktop` where platform dependencies are available.
- [ ] Commit with message `feat(client): add tauri webview shell`.

### Task 3: Connect SDK module inventory and lifecycle

**Files:**
- Modify: `rust-client/crates/belf-client-core/src/modules.rs`
- Modify: `rust-client/crates/belf-client-core/src/bridge.rs`
- Create: `rust-client/crates/belf-client-core/tests/module_lifecycle.rs`
- Create: `rust-client/apps/belf-desktop/tests/fixtures/registry.json`
- Create: `rust-client/apps/belf-desktop/tests/fixtures/modules/**`

**Interfaces:**
- Produces: registry-driven `start_enabled`, health projection, typed invocation, event polling, and shutdown.
- Consumes: no module-specific IDs; only registry metadata and declared command names.

- [ ] Write failing lifecycle tests using a fixture module for compatible, missing, disabled, timeout, crash, and clean shutdown states.
- [ ] Run the lifecycle tests and verify failure.
- [ ] Wire `belf-module-host` into `ModuleManager`; preserve WebView startup when any module fails.
- [ ] Run lifecycle and full Rust-client tests three times.
- [ ] Commit with message `feat(client): host sdk native modules`.

### Task 4: Package, document, and run CI checks

**Files:**
- Create: `rust-client/README.md`
- Create: `rust-client/docs/architecture.md`
- Create: `rust-client/docs/configuration.md`
- Create: `rust-client/docs/module-integration.md`
- Create: `rust-client/docs/packaging.md`
- Create: `rust-client/scripts/verify-runtime-package.sh`
- Create: `.github/workflows/rust-client.yml`

**Interfaces:**
- Produces: Windows NSIS/MSI, macOS app/DMG, and Linux AppImage/deb release configuration; runtime-package verification.

- [ ] Add failing repository contract tests or script assertions for required docs, CI targets, WebView runtime declarations, and absence of Rust/Cargo executables in package payloads.
- [ ] Run them and verify failure.
- [ ] Write complete docs, platform build jobs, installer smoke tests, cache rules, artifact inventory, and package verification.
- [ ] Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and shell syntax checks.
- [ ] Commit with message `build(client): package rust webview installers`.

## Completion checks

- [ ] The existing C# client diff contains no deleted monitoring source.
- [ ] Rust-client core and shell contract tests pass.
- [ ] At least the host-platform desktop binary builds locally; all installer targets are represented by CI jobs.
- [ ] Package documentation explicitly distinguishes build dependencies from endpoint runtime dependencies.
