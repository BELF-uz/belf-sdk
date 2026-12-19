# BELF SDK v1 Design

Date: 2026-12-19
Status: approved

## Intent

BELF SDK v1 defines a language-neutral module platform for BELF SaaS,
Self-hosted, desktop clients, and future third-party Marketplace modules. It
ships a Rust CLI that creates the canonical module layout, validates module
boundaries, generates host registries and language bindings, packages
reproducible artifacts, and provides complete module-author documentation.

The SDK must let developers use TypeScript, C#, Rust, Go, or another runtime
without giving a module direct access to another module's implementation or
database tables. The permanent module ID is the source of every technical name.

## Goals

- Make `belf module new <id>` produce a working, documented module skeleton.
- Keep one fixed architecture across languages and presets.
- Define Module Manifest v1 and Module Protocol v1 as language-neutral schemas.
- Derive directories, routes, permissions, events, errors, SQL names, storage
  paths, CSS namespaces, and translation namespaces from the immutable module ID.
- Generate registries so BELF Core never hard-codes module names.
- Make services independent of Express, jobs, and event adapters.
- Enforce module-owned data, contract-only dependencies, post-commit events,
  idempotent handlers, tenant/module/permission checks, forward-only migrations,
  PII hooks, frontend isolation, and uniform documentation.
- Prepare `belf-saas` to become a resilient frontend and backend host without
  changing that repository in this first SDK milestone.

## Non-goals

- Implement Marketplace billing, royalties, or tariffs in a module manifest.
- Move the current monitoring code in `belf-employee-monitoring` yet.
- Refactor `belf-saas`, `belf-self`, or `belf-client` in this repository.
- Execute unreviewed third-party JavaScript in the same origin as the BELF host.
- Provide a stable native ABI for in-process DLL/SO plugins.

## Immutable module identity and generated names

Module IDs use lowercase kebab-case and match
`^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$`. The ID never changes after data exists.
Display names may change independently. Existing BELF IDs such as `proctoring`
remain canonical even when a product or repository uses another display name.

The generator derives:

- SQL prefix: `calendar_`;
- API base: `/api/modules/calendar`;
- permission prefix: `calendar.`;
- event prefix: `calendar.`;
- error prefix: `CALENDAR_`;
- storage prefix: `modules/calendar/`;
- CSS prefix: `belf-module-calendar-`;
- translation prefix: `modules.calendar.`;
- generated registry key: `calendar`.

## Canonical module layout

Every generated module has the same top-level layout. Presets populate only the
files required by their runtime but retain the same boundaries.

```text
<module>/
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
│   ├── index.jsx
│   ├── routes.jsx
│   ├── menu.js
│   ├── i18n/{ru,en}.json
│   ├── styles/
│   └── tests/
├── tests/
│   ├── contracts/
│   ├── permissions/
│   ├── events/
│   └── integration/
├── docs/MODULE.md
└── README.md
```

Only `services/` contains business logic. HTTP routes, scheduled jobs, and event
handlers are adapters that validate input and invoke services.

## Manifest v1

`belf.module.yaml` is declarative and validated against the bundled JSON Schema.
It contains identity, compatibility, runtime, dependencies, capabilities,
routes, permissions, events, jobs, data ownership, personal-data declarations,
frontend contributions, and lifecycle hooks. It never contains a tariff or
price.

Every dependency is explicit in `dependsOn`. A module may consume only the
generated contract of a declared dependency. The CLI rejects imports of another
module's services, adapters, migrations, frontend source, or database objects.

## Language-neutral contracts

`contracts/module.contract.json` is the canonical, runtime-neutral contract.
Generated TypeScript, C#, Rust, and Go bindings are projections and must not be
edited. A contract describes commands, results, domain references, and events
using a deliberately small JSON-schema-compatible type subset.

Module Protocol v1 uses JSON messages with a versioned envelope so it works over
stdio, Windows named pipes, and Unix domain sockets. Privileged native modules
run out of process. The envelope contains protocol version, message ID, module
ID, organization ID when applicable, message kind, timestamp, idempotency key,
and a schema-validated payload.

## Data and transaction boundary

- A module owns only objects prefixed by its ID.
- Foreign keys may target BELF Core tables only.
- A reference to another module is stored as an opaque ID with no foreign key.
- Cross-module reads use generated contract clients; cross-module SQL joins are
  forbidden.
- Migrations are forward-only and each migration belongs to exactly one module.
- RPC functions and policies require negative tests for another organization,
  missing permission, and disabled module.
- Disabling a module stops execution but preserves its data.

Events are recorded in the publisher's transaction through an outbox interface
and become visible only after commit. Event payloads contain identifiers, not
copied entity contents. Every event has a stable event ID and idempotency key;
handlers persist their consumption state.

## Authorization order

Generated route adapters and host registry metadata enforce this order:

1. resolve and authorize the organization;
2. verify that the module is enabled;
3. verify the declared permission;
4. validate the request contract;
5. invoke the service.

Frontend visibility is not authorization. Backend, RPC, RLS, storage policies,
jobs, and event handlers enforce their own declared boundaries.

## Frontend host contract

The generated frontend registry contributes lazy routes, menu items, icons,
translations, permissions, and compatibility metadata to `belf-saas`. A module
uses only its generated `frontend/api.js` for requests and imports shared UI
components and design tokens from the public BELF frontend SDK.

Each module receives an independent error boundary, lazy-load boundary, and
compatibility check. It cannot call the native WebView bridge directly. The host
exposes versioned capabilities and renders an unavailable state when an older
client lacks one.

Reviewed first-party modules may be compiled into the host through the generated
registry. Untrusted third-party frontend modules must run on an isolated origin
inside a sandboxed iframe and use the same capability contract through a bridge.

Canonical IDs replace UI aliases: for example `messaging` and `proctoring` are
stable IDs, while existing `/communication` and `/control` paths may remain
legacy aliases.

## CLI surface

The first stable command family is:

```text
belf module new <id> [--preset <preset>] [--language <language>] [--in-place]
belf module add <kind> <name> [--path <module>]
belf module generate [path]
belf module validate [path]
belf module check [path]
belf module test [path]
belf module package [path] [--output <directory>]
belf registry build --modules-dir <directory> --output <file>
belf doctor
```

Presets are `fullstack`, `backend`, `frontend`, `native`, `wasm`, and
`integration`. Initial production templates cover TypeScript full-stack and C#
native modules; the manifest, contract format, validation, and generated
bindings remain language-neutral. Rust and Go bindings/templates share the same
protocol and can be added without changing the manifest.

`module add` supports route, permission, event, handler, job, migration, RPC,
page, and translation resources. It refuses collisions and modifies only
generated or explicitly owned sections.

## Generation and registries

Generated files carry a header and content hash. Manual changes fail validation.
Generation is deterministic: identical source files and CLI versions produce
identical outputs. A registry is sorted by module ID and contains no handwritten
module list.

The backend registry exposes manifest-defined implementations through
interfaces in `core/extensions`. The frontend registry exposes lazy module
descriptors. Core consumes these interfaces and never switches on a module ID.

## Packaging and supply chain

`belf module package` validates first, writes a deterministic archive, includes
the manifest, contracts, generated metadata, runtime artifacts, frontend assets,
documentation, migration inventory, and a SHA-256 file manifest. Private keys
are never accepted by the scaffold or committed. Marketplace signing and review
remain a server-side responsibility.

## Validation and tests

The CLI checks identity and naming, manifest schema, dependency declarations,
forbidden imports and SQL references, route authorization metadata, event shape,
idempotency declarations, migration ownership, PII hooks, frontend API usage,
translation parity, CSS namespace, documentation sections, and required tests.

The SDK uses unit tests for naming, parsing, generation, validation, registry
output, archive reproducibility, and unsafe paths. Golden fixtures prove that
TypeScript and C# templates conform to the same Module Protocol v1.

## Documentation set

All SDK documentation lives in `docs/` and includes architecture, manifest,
protocol, CLI, module authoring, frontend host integration, backend host
integration, security, database rules, testing, packaging, migration from the
current BELF repositories, and the uniform module documentation template.

## Delivery boundary

SDK v1 is complete when the Rust CLI builds and tests, creates deterministic
TypeScript full-stack and C# native reference modules, validates them, generates
language bindings and registries, packages reproducible archives, and all linked
Markdown documentation describes shipped behavior without placeholders.
