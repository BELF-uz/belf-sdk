# Module authoring

This guide takes a module from its permanent ID to a checked package. The
calendar examples use TypeScript, but the manifest, canonical contract, tests,
registry, and package rules are language-neutral.

## End-to-end workflow

First run the [quick start](../README.md#quick-start) to verify the base
toolchain. For a separate full-stack example start in another empty directory
with the same CLI on your PATH.

```bash
belf doctor
belf module new calendar --preset fullstack
cd calendar
belf module add route list-events
belf module add event event-created
belf module add job daily-reminder
belf module add migration create-events
belf module add rpc get-events
belf module add page overview
belf module generate
belf module validate
```

This creates a development skeleton. Add contract, permission and event
tests for the new resources before running the strict checks in sections
10 and 11. For a populated example see [Calendar](../examples/modules/calendar/README.md).

## 1. Freeze the module ID

Choose a lowercase kebab-case ID once. It becomes part of stored data, SQL
objects, API paths, permissions, event names, error codes, storage paths, CSS,
translations, generated bindings, and the registry. It cannot be treated as a
display alias.

Good IDs include `calendar`, `messaging`, and `employee-monitoring`. Decide
whether existing concepts such as `proctoring` and `employee-monitoring` are one
domain before either value reaches production data. Their display names and
legacy URLs can differ from the canonical ID.

## 2. Select a preset

- `fullstack`: TypeScript services, HTTP adapter, frontend, and a worker
  `runtime/index.js` that answers Module Protocol requests through `fetch`.
- `backend`: the same without frontend metadata.
- `frontend`: TypeScript service shell, worker, and frontend contribution.
- `native`: an out-of-process native module. C# by default; `--language rust`
  creates a Cargo package and `--language go` a Go module, each building one
  executable at `bin/<id>`; `--language python` creates a standard-library
  Python module, and `--language java` or `--language kotlin` a Maven project
  that builds `bin/<id>.jar`.
- `wasm`: minimal Rust WASM service shell, declared as a worker with a
  `.wasm` entrypoint.
- `integration`: JSON descriptor for a remote integration.

All presets create the same structural directories. Empty directories contain a
marker so the architecture is visible in version control.

## 3. Complete the manifest

Edit identity, compatibility, execution profiles, dependencies, personal-data categories,
and hooks in `belf.module.yaml`. Use `belf module add` for generated resources so
manifest and files change together.

If the module needs an installed BELF client, declare `clientRequirements` with
`required`, a semantic client version range, and capabilities prefixed by the
module ID. Do not infer this from the profile kind or hardcode a monitoring ID in
the host.

The manifest never contains a tariff. The host's entitlement system decides
which organization can enable a module; the module describes only technical
capabilities.

Read [Manifest v1](manifest-v1.md) before publishing a dependency or personal
data declaration.

## 4. Define the canonical contract

Edit `contracts/module.contract.json`, not generated language files. Use named
PascalCase types and the small v1 type set. Command IDs and event IDs begin with
the module ID.

Events contain required `...Id` fields or required `...Ids` arrays only. A
consumer that needs entity content calls an authorized command. This prevents
events from copying stale or personal data across module boundaries.

Run generation after every manifest or contract change:

```bash
belf module generate
```

Generated TypeScript, C#, Rust, Go, Python, Java, and Kotlin bindings are safe to
commit and must not be edited. Their source hash lets CI prove which canonical
contract produced them.

## 5. Implement services first

Place domain behavior in `services/`. A service accepts explicit input and
interfaces for databases, outboxes, clocks, or other capabilities. It must not
import Express, a host router, a WebView bridge, or another module's service.

```ts
export interface CalendarEvents {
  list(organizationId: string): Promise<string[]>;
}

export async function listEvents(
  store: CalendarEvents,
  organizationId: string,
) {
  return { eventIds: await store.list(organizationId) };
}
```

The HTTP adapter resolves organization, checks module enablement, checks the
permission, validates the contract, then invokes this service. An event adapter
claims the idempotency key before invoking its service. A job adapter receives
host scheduling context and invokes its service.

## 6. Add dependencies correctly

Declare each consumed module:

```yaml
dependsOn:
  - id: messaging
    version: "^1.0.0"
```

For example, replace the empty `dependsOn` list in `belf.module.yaml`
with the declaration above **before** adding the following subscription.
Run it only when the matching messaging contract is available. The registry
build also needs the dependency module at a compatible version.

```bash
belf module add handler messaging.message-created
belf module generate
belf module validate
```

TypeScript imports use only:

```ts
import type * as MessagingContracts from "@belf-module/messaging/contracts";
```

Equivalent generated aliases exist for C#, Rust, Go, and Python. Java and
Kotlin name another module's contracts by its package, `uz.belf.modules.<id without '-'>`. Never import a foreign
service, adapter, migration, frontend file, or table. Reactions that do not need
a synchronous response use events instead of direct calls.

## 7. Own data explicitly

Tables and functions begin with the SQL-safe module prefix. `calendar` owns
`calendar_events`; `employee-monitoring` owns names beginning with
`employee_monitoring_`. Foreign keys may reference BELF Core identity and
organization tables. A reference to another module remains an opaque ID without
a foreign key.

Use `belf module add migration create-events` to generate a table migration,
RLS policy, and denial test. Use `belf module add rpc get-events` to generate an
invoker RPC and denial test. Review all generated SQL for the real domain model.
See [Database and Supabase](database-and-supabase.md).

## 8. Declare personal data

List every personal-data category and field in `personalData`. When the list is
non-empty, implement and declare both export and deletion hooks. These hooks
support subject access and erasure workflows; they are not module-disable
hooks.

Disabling a module stops routes, jobs, events, and runtime execution but leaves
its data intact. Retention or erasure happens through an explicit governed
operation.

## 9. Build frontend contributions

Frontend routes and menu items are manifest data. Pages call only the module's
`frontend/api.js`, which delegates to a versioned host capability. They do not
call `fetch`, Supabase, Axios, a WebSocket, or a native bridge directly.

Keep `frontend/i18n/ru.json` and `frontend/i18n/en.json` in key parity. Both
`ru` and `en` appear in the manifest. CSS class names start with
`belf-module-<id>-`, and shared UI comes from the public BELF frontend SDK.

The `belf-saas` host owns lazy loading, compatibility checks, error boundaries,
authentication context, and unavailable states. Details are in
[Frontend host integration](frontend-host.md).

## 10. Add required tests

Strict checking requires tests for every active layer:

- contract types, commands, or events: `tests/contracts/`;
- routes or RPCs: `tests/permissions/`;
- event publication or subscription: `tests/events/`;
- every module: `tests/integration/`;
- a frontend contribution: `frontend/tests/`.

Each table policy and RPC also needs denial tests for a foreign organization,
missing permission, and a disabled module. The generated SQL tests are starting
points; run them against the host's Supabase/Postgres test environment.

Declare runtime commands in `tests.commands`. `belf module test` runs them only
after `belf module check` succeeds.

## 11. Check and package

Use the short validation loop while editing:

```bash
belf module validate --format human
```

Before review or release:

```bash
belf module generate
belf module check --format json
belf module test
belf module package --output artifacts
```

The package contains a sorted file inventory and `SHA256SUMS`. It is a build
artifact, not a marketplace signature. Publishing systems verify, scan, sign,
and distribute it separately.

## Reference modules

Two retained modules exercise the same manifest, protocol, validation, registry,
test, and package workflow:

- [`calendar`](../examples/modules/calendar/README.md) is a full-stack
  TypeScript module with a frontend contribution and no installed-client
  requirement;
- [`employee-monitoring`](../examples/modules/employee-monitoring/README.md) is
  a native C# module whose manifest requires a compatible BELF client and
  module-scoped monitoring capabilities.

Use them as executable architecture examples, not as files to copy by hand.
Create new modules with the CLI so every name continues to derive from the
immutable module ID.

## Adding another runtime language

A runtime integration must consume the canonical manifest, contract, and
Module Protocol v1. It needs:

1. a deterministic scaffold or documented manual layout;
2. generated contract bindings or a schema-validating client;
3. a host adapter for commands, results, events, errors, and health;
4. idempotency persistence and post-commit outbox support;
5. declared test commands;
6. packaging of its runtime entrypoint.

TypeScript, C#, Rust, Go, Python, Java, and Kotlin satisfy these for their runtimes. In the SDK, each
language is one pack in `crates/belf-sdk/src/languages/`: its scaffold templates
per runtime, the files `belf module add` writes, the contract binding generator,
import-boundary rules, source extensions, build directories, and the toolchain
`belf doctor` reports. Adding a language means adding one pack; the manifest and
protocol do not change.

The WASM preset stays a minimal Rust shell until the host-to-WASM interface is
defined. A worker host runs a `.wasm` entrypoint through its own JavaScript
shim, which will implement that interface.

## Review checklist

- The ID is final and all names derive from it.
- Services have no host-framework dependency.
- Dependencies expose only contracts.
- Routes use the required authorization order.
- Events are ID-only, after-commit, and idempotent.
- SQL owns only module objects and core foreign keys.
- Personal data and hooks are complete.
- Frontend requests use `api.js`; `ru` and `en` are in parity.
- All active layers and denial cases have tests.
- Generation, strict checking, tests, and packaging succeed from a clean tree.

## Preparing a commercial module

Choose a [profile](execution-profiles.md) supported by the target host.
Use the preset and language options in the [CLI](cli.md) and declare
additional profiles in the manifest. Test locally with the shared vectors
before sending the unsigned package to [release CI](packaging-and-publishing.md#promotion-inputs).
