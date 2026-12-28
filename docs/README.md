# BELF SDK documentation

BELF SDK defines a stable, language-neutral module boundary for BELF products.
The Rust CLI creates modules, derives every technical namespace from an
immutable module ID, generates bindings for several languages, validates
isolation rules, builds host registries, runs declared tests, and creates
reproducible packages.

The SDK does not require an immediate rewrite of the current BELF core. A C#
host, a future Rust host, `belf-saas`, and out-of-process monitoring modules can
all consume the same manifest, contract, registry, and Module Protocol v1.

## Reading paths

For a module author:

1. [Module authoring](module-authoring.md)
2. [Manifest v1](manifest-v1.md)
3. [Module Protocol v1](module-protocol-v1.md)
4. [CLI reference](cli.md)
5. [Testing](testing.md)
6. [Packaging and publishing](packaging-and-publishing.md)

For a BELF host developer:

1. [Architecture](architecture.md)
2. [Backend host integration](backend-host.md)
3. [Native module runtime](native-module-runtime.md)
4. [Frontend host integration](frontend-host.md)
5. [Database and Supabase](database-and-supabase.md)
6. [Events and jobs](events-and-jobs.md)
7. [Security model](security.md)
8. [Execution profiles](execution-profiles.md)
9. [Entitlement leases and integration status](entitlement-leases.md)

For migration work:

- [Migration from the current BELF architecture](migration-from-current-belf.md)
- [Generated names](reference/generated-names.md)
- [Diagnostic codes](reference/diagnostic-codes.md)
- [Uniform module documentation template](templates/module-documentation-template.md)

## Normative sources

The canonical machine-readable sources are:

- `belf.module.yaml`, validated by
  [`schemas/belf.module-v1.schema.json`](../schemas/belf.module-v1.schema.json);
- `contracts/module.contract.json`, validated by
  [`protocol/module-contract-v1.schema.json`](../protocol/module-contract-v1.schema.json);
- Module Protocol messages, validated by
  [`protocol/module-protocol-v1.schema.json`](../protocol/module-protocol-v1.schema.json).

The Markdown guides explain those files but do not replace them. When prose and
a shipped schema differ, the schema and the CLI implementation define v1
behavior.

## Core guarantees

- A module ID is permanent and matches
  `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$`.
- Business logic remains in `services/` and is independent of Express or any
  other transport framework.
- Another module is visible only through its canonical contract and an explicit
  `dependsOn` entry.
- Database tables, functions, migrations, storage paths, permissions, events,
  errors, routes, CSS classes, and translation keys are module-namespaced.
- Cross-module SQL joins and foreign keys are rejected. Foreign keys may target
  BELF Core tables.
- Events are ID-only, appear after commit, and require idempotent consumers.
- Every protected route checks organization, enabled module, permission, then
  request contract before invoking a service.
- Frontend modules use `frontend/api.js`; Russian (`ru`) and English (`en`)
  translation keys stay in parity.
- Installed-client requirements are declarative per module; without a compatible
  client, only that module becomes unavailable and browser BELF keeps working.
- Disabling a module never deletes its data.
- Generated artifacts and packages are deterministic for identical inputs and
  SDK versions.

## Current v1 scope

Production scaffolds cover TypeScript full-stack/backend/frontend modules and
C#, Rust, Go, Python, Java, and Kotlin native modules. Minimal Rust WASM and JSON integration presets
are also available. Canonical contracts generate TypeScript, C#, Rust, Go, Python, Java, and Kotlin bindings,
so a new runtime can be added without changing the manifest or protocol.

Marketplace signing, remote attestation, database execution, and host-specific
sandbox implementation remain responsibilities of the deployment and release
systems. The SDK validates inputs and produces the artifacts those systems
consume.

Release engineers should pin the [commercial contract checksums](entitlement-leases.md#conformance-handoff)
and provision [package trust inputs](packaging-and-publishing.md#promotion-inputs) independently.
