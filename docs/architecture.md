# Architecture

BELF SDK separates a stable module model from each host and runtime. The Rust
CLI is build-time tooling; it is not the BELF application core. Its outputs can
be consumed by the `belf-saas` backend (TypeScript in a Cloudflare Worker, or
Node.js when self-hosted), BELF Client on employee computers, native workers, or
a future Rust core.

## Architectural boundaries

There are five boundaries:

1. **Canonical source boundary.** `belf.module.yaml` declares capabilities and
   `contracts/module.contract.json` declares language-neutral messages.
2. **Module implementation boundary.** Domain behavior lives in `services/`.
   HTTP, event, and job code in `adapters/` translates host calls into service
   calls.
3. **Host discovery boundary.** `belf registry build` creates the only module
   list a host needs. Core code must not switch on module IDs.
4. **Runtime boundary.** Module Protocol v1 carries commands, results, events,
   errors, and health messages across process or language boundaries.
5. **Data boundary.** A module owns its tables, functions, policies, migrations,
   and storage prefix. Other modules receive IDs and use contracts.
6. **Installed-client boundary.** A module declares the versioned native
   capabilities it needs. Browser-only BELF and unrelated modules do not depend
   on those capabilities.

```text
module sources
  ├─ belf.module.yaml
  └─ contracts/module.contract.json
          │
          ├─ belf module generate ──> TS / C# / Rust / Go bindings
          ├─ belf module check    ──> stable diagnostics
          ├─ belf registry build ──> host registry JSON
          └─ belf module package ──> reproducible .belf.zip

host registry
  ├─ backend extension loader ──> route / RPC / job / event adapters
  └─ frontend extension loader ─> lazy route / menu / translation descriptors
```

## Sources of truth and projections

Only the manifest and canonical contract are edited as sources of truth.
Everything in `contracts/generated/`, the host registry, and the package
inventory is a projection. Generated bindings carry a source hash and are
rejected after manual modification.

This division prevents language-specific types from becoming the platform
contract. A C# monitoring module and a TypeScript calendar module describe the
same command and event semantics in JSON, then consume generated native types.

## Canonical module layout

```text
<module-id>/
├── belf.module.yaml
├── contracts/
│   ├── module.contract.json
│   └── generated/
├── services/
├── adapters/
│   ├── http/
│   ├── events/
│   └── jobs/
├── db/
│   ├── migrations/
│   ├── functions/
│   ├── policies/
│   └── tests/
├── frontend/
│   ├── api.js
│   ├── i18n/
│   ├── pages/
│   ├── styles/
│   └── tests/
├── tests/
│   ├── contracts/
│   ├── permissions/
│   ├── events/
│   └── integration/
└── docs/MODULE.md
```

All presets create the fixed directories. A preset may leave an inapplicable
directory empty, but tools can still rely on one layout.

## Request lifecycle

A host mounts a manifest route through an extension interface. The adapter must
perform these operations in order:

1. resolve and authorize the organization;
2. verify that the module is enabled for that organization;
3. verify the declared permission for the actor;
4. validate the request against the declared contract;
5. invoke a framework-independent service.

The frontend menu is never an authorization control. Backend routes, RPCs, RLS
policies, storage access, jobs, and event handlers enforce their own boundary.

## Dependency lifecycle

`dependsOn` is a directed, versioned graph. Registry generation refuses a
missing dependency, an incompatible semantic version, a duplicate module ID,
or a cycle. A consumer may import only the dependency contract entrypoint. It
must not import another module's service, adapter, frontend, migration, or
database implementation.

Synchronous cross-module behavior uses a generated contract client. Asynchronous
reaction uses an event. Database IDs remain opaque: a module can store another
module's entity ID, but it does not create a foreign key or join the foreign
table.

## Backend and frontend registries

The generated registry is sorted and deterministic. Each backend descriptor
contains runtime information, dependencies, permissions, routes, events, jobs,
and RPC IDs. Each optional frontend descriptor contains an entrypoint, routes,
menu items, and locales.

The registry describes contributions; it does not execute them. Host code owns
loading, error boundaries, compatibility checks, process supervision, and the
versioned capability implementation. Optional `clientRequirements` travels in
the same descriptor, so the host can show a module-scoped install/upgrade state
without a module-name branch. See [Backend host integration](backend-host.md)
and [Frontend host integration](frontend-host.md).

## Runtime placement

In-process modules are appropriate only for reviewed code compiled with the
host. Privileged native or third-party modules should run out of process and
communicate with Module Protocol v1 over stdio, a Unix domain socket, or a
Windows named pipe. Untrusted frontend code should use an isolated origin and a
sandboxed iframe rather than the main `belf-saas` JavaScript realm.

An installed desktop client is not a prerequisite for base BELF. A module such
as employee monitoring can require it declaratively. When the client is absent
or incompatible, that module alone is unavailable; authentication, navigation,
and browser-capable modules continue normally.

## Rust core versus C# core

The SDK deliberately makes this a host decision.

Keeping the current core in C# has the lowest near-term migration risk: existing
authentication, database access, deployment knowledge, and monitoring code can
remain in place while module boundaries are introduced. Generated C# contracts
and a C# implementation of the host extension interfaces are enough to adopt
the SDK.

A Rust core can later reduce runtime footprint, make concurrency and process
supervision explicit, and share types with the CLI. Its cost is a broad rewrite,
new operational expertise, interop work with existing C# services, and a larger
regression surface. Rust is most valuable first in isolated native components
where performance, resource control, or sandboxing justify it.

For the current BELF architecture, the recommended sequence is to keep the host
core stable, extract employee monitoring as a native module, make `belf-saas`
registry-driven, and measure the remaining core bottlenecks before deciding on a
core rewrite. The detailed sequence is in
[Migration from the current BELF architecture](migration-from-current-belf.md).

## Versioning

Three versions move independently:

- the module semantic version;
- the BELF Core compatibility range in the manifest;
- the protocol major version, fixed to `1` in this release.

A module version changes when its public contract or behavior changes. A host
loads a module only when its core range and protocol version are supported.
Breaking protocol evolution requires a new protocol version rather than an
in-place reinterpretation of v1.
