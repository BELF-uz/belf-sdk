# Calendar module

## Overview

`calendar` is the permanent module ID. The display name may change; the ID
and every namespace derived from it must not change after data exists.

## Identity and compatibility

- Module ID: `calendar`
- Manifest: `belf.module.yaml`
- Protocol: BELF Module Protocol v1
- Installed client: not required; the module works in a standard browser

## Architecture

Business logic is isolated in `services/`. Code in `adapters/` connects that
logic to host routes, events, and jobs without leaking framework dependencies
into services.

## Contracts and dependencies

The canonical contract is `contracts/module.contract.json`. Generated bindings
are read-only projections. Every consumed module must be listed in `dependsOn`.

## Permissions and routes

Every entry checks organization, enabled module, permission, then request
contract before calling a service.

## Events and jobs

Events are published after commit, contain IDs only, and use idempotency keys.
Event handlers persist consumption state and are safe to retry.

## Data and personal data

Database objects use the `calendar_` prefix. Storage paths use
`modules/calendar/`. Personal-data categories and export/deletion hooks are
declared in the manifest. Disabling the module preserves its data.

## Frontend

Frontend contributions are declared in the manifest. Network calls go through
`frontend/api.js`; styles use the `belf-module-calendar-` namespace; translations are
kept in parity for Russian and English.

## Testing

Contract, permission-denial, event, database-policy, frontend, and integration
tests live in their fixed directories and run through `belf module test`.

## Operations and lifecycle

Forward-only migrations are applied per module. Enable/disable hooks must be
idempotent; disable never removes module data.
