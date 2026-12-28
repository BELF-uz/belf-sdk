# Manifest v1

`belf.module.yaml` is the declarative inventory of a module. It is parsed with
unknown fields denied and validated semantically by the CLI. The bundled schema
is [`schemas/belf.module-v1.schema.json`](../schemas/belf.module-v1.schema.json).

The manifest declares what a module contributes. It does not contain prices or
tariffs; commercial entitlements belong to the host billing and entitlement
layer.

## Complete field reference

| Field | Required | Meaning |
| --- | --- | --- |
| `schemaVersion` | yes | Manifest format; must be `1`. |
| `id` | yes | Permanent lowercase kebab-case module ID. |
| `displayName.en`, `displayName.ru` | yes | Mutable user-facing English and Russian names. |
| `version` | yes | Module semantic version. |
| `compatibility.core` | yes | Semantic version requirement for BELF Core. |
| `compatibility.protocol` | yes | Module Protocol version; must be `1`. |
| `executionProfiles` | one of | Nonempty list of profiles, see below and the [execution profiles guide](execution-profiles.md). |
| `runtime` | one of | Legacy single runtime, normalized into one `legacy` profile. |
| `runtime.kind` | with `runtime` | `node` or `wasm` (become `worker`), `native` (becomes `native-sidecar`), or `remote` (becomes `saas-service`). |
| `runtime.language` | with `runtime` | Runtime language label such as `typescript` or `csharp`. |
| `runtime.entrypoint` | with `runtime` | Safe module-relative runtime entrypoint. |
| `clientRequirements` | no | Installed-client requirement, version range, and namespaced capabilities. |
| `dependsOn` | yes | Explicit module dependencies and version requirements. |
| `permissions` | yes | Permission IDs owned by this module. |
| `routes` | yes | Backend HTTP contributions and authorization metadata. |
| `rpcs` | no | Database RPC contributions; omitted when empty. |
| `events` | yes | Published and subscribed events. |
| `jobs` | yes | Scheduled job contributions. |
| `data` | yes | Tables, storage prefixes, and migration mode. |
| `personalData` | yes | Personal-data categories and lifecycle properties. |
| `hooks` | yes | Enable, disable, export, and deletion hook entrypoints. |
| `frontend` | no | Frontend entrypoint, routes, menus, and locales. |
| `tests.commands` | yes | Test commands executed directly by `belf module test`. |

## Full example

```yaml
schemaVersion: 1
id: calendar
displayName:
  en: Calendar
  ru: Календарь
version: 1.2.0
compatibility:
  core: ">=1.0.0, <2.0.0"
  protocol: 1
runtime:
  kind: node
  language: typescript
  entrypoint: runtime/index.js
clientRequirements:
  required: false
  version: ">=1.4.0, <2.0.0"
  capabilities:
    - calendar.native-notifications
dependsOn:
  - id: messaging
    version: "^1.0.0"
permissions:
  - id: calendar.read
  - id: calendar.list-events
  - id: calendar.get-events
routes:
  - id: calendar.list-events
    method: POST
    path: /list-events
    permission: calendar.list-events
    handler: adapters/http/calendar-list-events-route
    authorization: [organization, module, permission, contract]
rpcs:
  - id: calendar.get-events
    function: calendar_get_events
    permission: calendar.get-events
events:
  publishes:
    - id: calendar.event-created
      contract: EventCreatedPayload
      delivery: after-commit
  subscribes:
    - id: messaging.message-created
      handler: adapters/events/calendar-messaging-message-created-handler
      idempotent: true
jobs:
  - id: calendar.daily-reminder
    schedule: "0 9 * * *"
    handler: adapters/jobs/calendar-daily-reminder-job
data:
  tables: [calendar_events]
  storage: [modules/calendar/]
  migrations: forward-only
personalData:
  - category: calendar-attendance
    fields: [employeeId, eventId]
    exportable: true
    erasable: true
hooks:
  exportPersonalData: services/calendar-export-personal-data
  deletePersonalData: services/calendar-delete-personal-data
frontend:
  entrypoint: frontend/index.jsx
  routes:
    - id: calendar
      path: /calendar
      component: CalendarRoot
  menu:
    - id: calendar
      route: /calendar
      label: modules.calendar.menu
  translations: [ru, en]
tests:
  commands:
    - npm test
```

## Execution profiles

Declare either `executionProfiles` or the legacy `runtime`, never both. Every
profile has a unique kebab-case `id`, a `kind`, a nonempty `language` and a
`transport`. All paths are module-relative and must exist in the package.

| Kind | Transport and lifecycle | Files |
| --- | --- | --- |
| `worker` | `https` | `entrypoint` ending in `.js`, `.mjs` or `.wasm` |
| `saas-service` | `https` | `entrypoint` and the `dockerfile` BELF CI builds the image from |
| `web-extension` | `https` | `entrypoint` of the UI; the host assigns the origin |
| `native-sidecar` | `stdio` with `child-process`, or `named-pipe`/`unix-socket` with `system-service` | `entrypoint`, or `platforms` mapping runtime identifiers to executables |

`platforms` keys are `linux-arm64`, `linux-x64`, `osx-arm64`, `osx-x64`,
`win-arm64` and `win-x64`. Use them for languages that compile per platform
(Rust, Go, C# Native AOT) and name each file exactly, `.exe` included. Use a
single `entrypoint` for a file that runs everywhere, such as a JAR, a Python
script or a framework-dependent .NET assembly. A module has at most one
`stdio` child-process profile. Manifests never name a container image or an
origin: both are deployment decisions of the host.

```yaml
executionProfiles:
  - id: api
    kind: worker
    language: typescript
    entrypoint: runtime/index.js
    transport: https
  - id: desktop
    kind: native-sidecar
    language: rust
    platforms:
      win-x64: bin/win-x64/calendar.exe
      osx-arm64: bin/osx-arm64/calendar
      linux-x64: bin/linux-x64/calendar
    transport: stdio
    lifecycle: child-process
  - id: ui
    kind: web-extension
    language: typescript
    entrypoint: frontend/index.jsx
    transport: https
```

## Identity and naming

The ID must match `^[a-z][a-z0-9]*(?:-[a-z0-9]+)*$`. It is stored in data and
must never be renamed after deployment. A display name may change.

Permissions and events start with `<id>.`; SQL objects start with the ID after
hyphens are converted to underscores; storage starts with `modules/<id>/`.
See [Generated names](reference/generated-names.md) for the complete mapping.

## Compatibility and dependencies

`compatibility.core` and every dependency `version` are semantic version
requirements. A module cannot depend on itself or list the same dependency
twice. `belf registry build` verifies that every dependency exists, satisfies
the requirement, and does not create a cycle.

Declaring `dependsOn` grants access only to the dependency's generated contract.
It does not grant database or implementation access.

## Installed-client requirements

`clientRequirements` is optional. Omit it when the module works entirely in the
browser/server host. When present:

- `required` says whether the whole module needs a compatible installed client;
- `version` is a semantic version requirement for that client;
- `capabilities` is a non-empty, unique list starting with `<module-id>.`.

```yaml
clientRequirements:
  required: true
  version: ">=1.4.0, <2.0.0"
  capabilities:
    - employee-monitoring.system-events
    - employee-monitoring.screen-capture
```

The generated registry carries this declaration. With `required: true`, a host
that cannot establish a compatible client handshake shows an unavailable or
installation state for this module only. The rest of BELF remains usable in a
normal browser. With `required: false`, the host can mount browser functionality
and gate only the listed enhanced features.

## Routes and RPCs

Every route references a declared permission and uses this exact authorization
sequence:

```yaml
authorization: [organization, module, permission, contract]
```

Route paths start with `/`; handler paths are safe and module-relative. An RPC
ID and SQL function are module-owned, and the RPC references a declared
permission. The generated SQL is `SECURITY INVOKER`, revokes default public
execution, and calls the core access guard.

## Events and jobs

Published event IDs belong to the publisher and use `delivery: after-commit`.
The named payload also exists in the canonical contract. Subscriptions may name
this module or a declared dependency and must set `idempotent: true`.

Job IDs belong to the module. `schedule` is passed to the host scheduler; the
host owns parsing and execution policy. Handlers remain adapters and delegate to
services.

## Data and personal data

Tables use the module SQL prefix and storage paths use the module storage
prefix. `data.migrations` is always `forward-only`. A module can reference core
tables with foreign keys, but it stores another module's identifier without a
foreign key.

Each `personalData` entry names a category, its fields, and whether the data is
exportable and erasable. Any non-empty declaration requires both
`exportPersonalData` and `deletePersonalData` hook files. `onDisable` must not
delete data.

Optional hook keys are omitted when unused; they are not written as `null`.
Every declared hook path must remain within the module root.

## Frontend declaration

`frontend` is omitted for modules without UI. When present, it declares a safe
entrypoint, lazy route descriptors, menu descriptors, and both `ru` and `en`.
The JSON keys in `frontend/i18n/ru.json` and `frontend/i18n/en.json` must stay in
parity. Menu visibility is presentation only, not authorization.

## Tests

`tests.commands` is an argument-vector command list, not a shell script. Quoted
arguments and escapes are supported; pipes, redirections, and variable
expansion are not interpreted unless an explicit shell executable is named.
Commands run in the module root after strict validation succeeds.

## Validation levels

`belf module validate` checks canonical structure, manifest and contract
semantics, imports, SQL isolation, authorization order, event rules, personal
data, and frontend isolation.

`belf module check` adds documentation, required test layers, denial coverage,
and generated-file hash checks. Testing and packaging always use the strict
level. See [CLI reference](cli.md) and [Diagnostic codes](reference/diagnostic-codes.md).

## Commercial identity

Use the immutable module ID and a declared profile ID in
[promotion metadata](packaging-and-publishing.md#promotion-inputs).
Keep prices, plans, tariffs, provider IDs and subscription states in the
server catalog. Profile selection alone cannot grant access.
