# BELF Employee Monitoring Mirror Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Create a standalone `employee-monitoring` native C# module by copying monitoring capabilities from the current client while leaving every original C# client source file in place.

**Architecture:** The SDK native C# layout separates framework-independent services, platform adapters, protocol transport, and module-owned storage. Copied services depend on small local ports instead of the old client's monolithic transport. A stdio adapter implements Module Protocol v1.

**Tech Stack:** .NET 10, C#, NativeAOT/self-contained publish, System.Text.Json, xUnit, BELF Module Protocol v1.

**Spec:** `../belf-sdk/docs/superpowers/specs/2026-12-20-belf-native-client-monitoring-design.md`

## Global Constraints

- Canonical immutable module ID is `employee-monitoring`; `proctoring` is only a documented legacy alias.
- Copy source behavior; do not delete or rename originals under `belf-client/client`.
- Keep business logic in `services/`; platform and stdio details belong in adapters.
- Events carry opaque IDs only and handlers/commands are idempotent.
- The module owns its queue/artifacts and never writes another module's storage.
- A published runtime must not require a .NET SDK on the employee computer.

## Review Focus

- Accidental references back to `BelfProctor` assemblies, client configuration/secrets, or HTTP transport.
- Screenshot and activity personal-data handling, arbitrary filesystem paths, and unbounded queues.
- Platform guards and NativeAOT-incompatible reflection/dynamic serialization.

---

### Task 1: Scaffold the canonical native module and contracts

**Files:**
- Create: `belf.module.yaml`
- Create: `contracts/module.contract.json`
- Create: `contracts/generated/EmployeeMonitoringContracts.g.cs`
- Create: `src/Belf.EmployeeMonitoring/Belf.EmployeeMonitoring.csproj`
- Create: `tests/Belf.EmployeeMonitoring.Tests/Belf.EmployeeMonitoring.Tests.csproj`
- Create: `Belf.EmployeeMonitoring.slnx`
- Create: `README.md`
- Create: `docs/MODULE.md`

**Interfaces:**
- Produces: commands `employee-monitoring.status`, `employee-monitoring.capture-screenshot`, `employee-monitoring.read-observation`, and `employee-monitoring.acknowledge-observation`; event `employee-monitoring.observation-available` with ID-only payload.

- [ ] Generate the SDK native C# scaffold and add failing contract tests for canonical identity, protocol v1, ID-only events, declared client capabilities, and no legacy ID in persisted contracts.
- [ ] Run SDK `module check` plus `dotnet test` and verify failures before implementation.
- [ ] Complete the manifest/contract, regenerate bindings, and create the solution/projects/docs.
- [ ] Run contract tests and SDK strict check; verify all pass.
- [ ] Commit with message `feat(monitoring): scaffold employee monitoring module`.

### Task 2: Copy monitoring domain and platform services

**Files:**
- Create: `src/Belf.EmployeeMonitoring/models/**`
- Create: `src/Belf.EmployeeMonitoring/services/**`
- Create: `src/Belf.EmployeeMonitoring/adapters/platform/**`
- Create: `tests/Belf.EmployeeMonitoring.Tests/services/**`
- Create: `tests/Belf.EmployeeMonitoring.Tests/parity/**`

**Interfaces:**
- Produces: local `IActivityMonitor`, `ISystemMonitor`, `IScreenshotCapture`, `IWorkTracker`, and immutable observation models.
- Sources: corresponding models/services from `../belf-client/client`, copied without removing originals.

- [ ] Add failing parity/unit tests for activity state, system-event mapping, screenshot metadata/redaction, work-session transitions, cancellation, and unsupported-platform behavior.
- [ ] Run the focused tests and verify failure.
- [ ] Copy and namespace the source slices, moving OS-specific calls behind adapters while preserving observable behavior.
- [ ] Run focused tests on the host platform and verify all pass.
- [ ] Prove with `git -C ../belf-client diff --diff-filter=D -- client` that no original source was deleted.
- [ ] Commit with message `feat(monitoring): mirror client capture services`.

### Task 3: Add module-owned storage and protocol adapter

**Files:**
- Create: `src/Belf.EmployeeMonitoring/storage/IObservationStore.cs`
- Create: `src/Belf.EmployeeMonitoring/storage/FileObservationStore.cs`
- Create: `src/Belf.EmployeeMonitoring/adapters/protocol/ProtocolEnvelope.cs`
- Create: `src/Belf.EmployeeMonitoring/adapters/protocol/StdioModuleServer.cs`
- Create: `src/Belf.EmployeeMonitoring/Program.cs`
- Create: `tests/Belf.EmployeeMonitoring.Tests/storage/**`
- Create: `tests/Belf.EmployeeMonitoring.Tests/protocol/**`

**Interfaces:**
- Produces: bounded module-owned artifact storage and protocol command/event loop on stdin/stdout.
- Guarantees: stdout contains only envelopes; content is fetched by opaque ID; events contain IDs only.

- [ ] Write failing tests for path escape, quota, atomic write, duplicate acknowledgement, malformed/oversized frames, status, screenshot command, observation read/acknowledge, ID-only event, and stderr diagnostics.
- [ ] Run focused tests and verify failure.
- [ ] Implement storage and protocol adapters using source-generated JSON metadata suitable for NativeAOT.
- [ ] Run protocol/storage tests and an end-to-end stdio fixture.
- [ ] Commit with message `feat(monitoring): serve observations over module protocol`.

### Task 4: Wire orchestration without the old transport monolith

**Files:**
- Create: `src/Belf.EmployeeMonitoring/services/IEmployeeMonitoringSink.cs`
- Create: `src/Belf.EmployeeMonitoring/services/EmployeeMonitoringService.cs`
- Create: `src/Belf.EmployeeMonitoring/adapters/protocol/ProtocolObservationSink.cs`
- Create: `tests/Belf.EmployeeMonitoring.Tests/services/EmployeeMonitoringServiceTests.cs`
- Modify: `src/Belf.EmployeeMonitoring/Program.cs`
- Modify: `docs/MODULE.md`

**Interfaces:**
- Produces: start/stop/status lifecycle and observation delivery independent of HTTP/client implementation.
- Replaces in the new module only: direct dependency on old `DataTransmissionService`.

- [ ] Write failing orchestration tests for start/stop idempotency, capture scheduling, offline queueing, cancellation, and sink failure isolation.
- [ ] Run focused tests and verify failure.
- [ ] Implement orchestration and protocol sink; keep original client transport untouched.
- [ ] Run full module tests and SDK strict check.
- [ ] Commit with message `feat(monitoring): orchestrate copied monitoring services`.

### Task 5: Self-contained packaging and CI

**Files:**
- Create: `.github/workflows/ci.yml`
- Create: `scripts/build-module.ps1`
- Create: `scripts/verify-package.ps1`
- Create: `docs/BUILDING.md`
- Modify: `belf.module.yaml`
- Modify: `README.md`

**Interfaces:**
- Produces: self-contained/NativeAOT runtime artifacts for supported RIDs and an SDK `.belf.zip` package.

- [ ] Add failing script assertions for required RID artifacts, manifest entrypoint, hashes, no SDK/runtime dependency markers, and protocol smoke response.
- [ ] Run assertions and verify failure before artifacts exist.
- [ ] Implement cross-platform publish jobs, SDK generation/check/package steps, artifact verification, and complete build/runtime documentation.
- [ ] Run `dotnet test`, host-RID publish, protocol smoke, and SDK `module check`/`module package`.
- [ ] Commit with message `build(monitoring): publish self-contained module`.

## Completion checks

- [ ] `employee-monitoring` is the only canonical ID in manifest/contracts/storage paths.
- [ ] The standalone module compiles without referencing the old client project.
- [ ] No original C# monitoring file is deleted.
- [ ] Protocol integration with the Rust host fixture passes.
- [ ] Documentation states what remains for browser activity, policy/reporting, stability, and live-view parity if those slices are not yet enabled.
