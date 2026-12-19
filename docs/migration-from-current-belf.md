# Migration from the current BELF architecture

The migration goal is modularity without a risky all-at-once rewrite. The Rust
SDK and CLI can define boundaries while the current C# core, `belf-saas`, and
existing clients continue to operate.

## Migration sequence

1. inventory current domains, routes, tables, jobs, events, UI screens, native
   functions, personal data, and dependencies;
2. choose and freeze canonical module IDs;
3. introduce host extension interfaces and generated registry loading;
4. make `belf-saas` mount frontend contributions from the registry;
5. extract employee monitoring into a native module behind Module Protocol v1;
6. move remaining domains one bounded context at a time;
7. remove legacy direct imports and handwritten registration after parity;
8. decide whether any measured core concern justifies a later Rust rewrite.

Each step is deployable and reversible at the host-routing level.

## Browser-first BELF

Base BELF must work in a normal browser with no installed desktop client. Core
authentication, organization management, ordinary SaaS modules, and their
frontend routes cannot depend on monitoring code.

Employee monitoring can declare:

```yaml
clientRequirements:
  required: true
  version: ">=1.4.0, <2.0.0"
  capabilities:
    - employee-monitoring.system-events
    - employee-monitoring.screen-capture
```

When no compatible client is connected, `belf-saas` renders an install or
upgrade state only for that module. Other modules and navigation remain usable.
The host evaluates registry metadata and capability handshake results; it never
contains a special `if employee-monitoring` branch.

If a module sets `required: false`, the host may load its browser functionality
and gate only features that need the listed client capabilities.

## Canonical ID decisions

Create an explicit mapping before moving data:

| Current concept | Candidate canonical ID | Legacy aliases |
| --- | --- | --- |
| communication/chat | `messaging` | `/communication` |
| calendar | `calendar` | existing calendar routes |
| employee control/proctoring | choose `employee-monitoring` or `proctoring` once | `/control` |

The table records a decision, not an automatic rename. If production data
already stores one ID, preserve it. Display names and route aliases can retain
familiar wording while storage, events, permissions, and registry use the
canonical ID.

## Host seam first

Before extracting business logic, add generic host seams:

- a registry loader;
- backend `core/extensions` interfaces;
- one generic module route dispatcher;
- outbox and idempotent event infrastructure;
- organization/module/permission access helpers;
- frontend capability creation and module-scoped boundaries;
- installed-client capability handshake and unavailable state.

Initially, adapters can point to existing in-process implementations. This
proves discovery and authorization without changing domain behavior.

## Extracting employee monitoring

Move current C# system-monitoring behavior into the `belf-employee-monitoring`
module repository while preserving C# for the first extraction:

1. define commands, results, health, and ID-only events in the canonical JSON
   contract;
2. generate C# bindings;
3. move pure policies and decisions into `services/`;
4. wrap operating-system APIs in explicit capability adapters;
5. add a Module Protocol process adapter and health endpoint;
6. declare installed-client version and namespaced capabilities;
7. declare every collected personal-data category, export/delete hooks, and
   retention behavior;
8. run old and new implementations against recorded non-sensitive fixtures;
9. enable the module for an internal organization, then a limited cohort;
10. remove the old in-core implementation after parity and rollback evidence.

The module can later replace selected internals with Rust if profiling shows a
benefit. Its public contract and registry identity do not change with the
implementation language.

The retained
[`employee-monitoring` reference module](../examples/modules/employee-monitoring/README.md)
demonstrates this browser-first split, including declarative client capability
requirements, C# compilation, personal-data hooks, and the common CLI workflow.
The [`calendar` reference module](../examples/modules/calendar/README.md)
demonstrates a full-stack browser module that has no installed-client
dependency.

## `belf-saas` migration

Replace handwritten screen/menu imports incrementally:

1. generate a registry containing one migrated module;
2. adapt its existing page to a registry entrypoint;
3. route requests through `frontend/api.js` and host capabilities;
4. add module-specific lazy, error, disabled, incompatible, and client-missing
   states;
5. keep a host-owned legacy URL redirect;
6. compare behavior and telemetry;
7. repeat for the next module.

Do not allow a migrated frontend to call Supabase or the native client directly.
The host remains the authorization and capability broker.

## Data migration

Inventory table ownership before moving SQL. Assign each table to core or one
module. Introduce module-prefixed objects additively, backfill in bounded
batches, verify counts and hashes, switch reads, then switch writes. Store
foreign module IDs without adding cross-module foreign keys.

Keep compatibility views or core adapters only for a measured transition. New
module code never treats them as a permanent contract. All new policies and RPCs
receive the three denial tests.

## Contract migration

For an existing direct call:

1. identify the smallest command input and output;
2. express it with supported contract types;
3. add the provider to the consumer's `dependsOn`;
4. generate both language bindings;
5. replace the direct call with a contract client;
6. use an event instead when no immediate result is required;
7. delete the implementation import after parity.

Avoid copying broad internal DTOs into the contract. Contracts are deliberately
narrow and versioned.

## Core language decision

Keep the core in C# during module extraction unless a measured constraint
cannot be solved safely there. Benefits are lower regression risk, retained team
knowledge, and reuse of existing authentication, data, and deployment systems.

Consider a Rust core only after the registry and protocol are stable. Evaluate
process density, latency, memory, supervision, security, deployment, hiring,
debugging, and interop with remaining C# services. Build a parity harness and
migrate one generic host function before committing to a full rewrite.

Rust remains a strong choice for the SDK CLI and selected native components
without forcing every BELF service to use Rust.

## Rollout and rollback

Use organization-level feature rollout. For each module version retain:

- prior and new package/registry hashes;
- compatible database state;
- enablement cohort;
- protocol and client compatibility;
- parity and error metrics;
- an operator action to disable the module and restore the prior route target.

Forward-only migrations mean rollback normally reactivates compatible prior code
or deploys a forward repair. Disabling preserves data and evidence.

## Completion criteria

A domain is migrated when core contains no module-name branch, consumers use
only declared contracts/events, SQL ownership is explicit, authorization and
denial tests pass, UI mounts through the registry, browser-only behavior is
preserved, client requirements are declarative, package/release evidence exists,
and the legacy implementation can be removed without losing rollback control.
