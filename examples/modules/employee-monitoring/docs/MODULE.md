# Employee Monitoring module

## Overview

`employee-monitoring` is the permanent module ID. The display name may change; the ID
and every namespace derived from it must not change after data exists.

## Identity and compatibility

- Module ID: `employee-monitoring`
- Manifest: `belf.module.yaml`
- Protocol: BELF Module Protocol v1
- Installed client: required, version `>=1.4.0, <2.0.0`
- Capabilities: `employee-monitoring.system-events`,
  `employee-monitoring.screen-capture`

## Architecture

Business logic is isolated in `services/`. Code in `adapters/` connects that
logic to host routes, events, and jobs without leaking framework dependencies
into services. Operating-system monitoring runs in the installed native client,
not in the browser or the general BELF SaaS process.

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

Database objects use the `employee_monitoring_` prefix. Storage paths use
`modules/employee-monitoring/`. Personal-data categories and export/deletion hooks are
declared in the manifest. Disabling the module preserves its data.

## Frontend

This native module has no embedded frontend contribution. `belf-saas` reads
`clientRequirements` from the registry and shows an install or upgrade state
only for employee monitoring when the client is unavailable. The rest of BELF
continues to work in a standard browser.

## Testing

Contract, permission-denial, event, database-policy, frontend, and integration
tests live in their fixed directories and run through `belf module test`.

## Operations and lifecycle

Forward-only migrations are applied per module. Enable/disable hooks must be
idempotent; disable never removes module data.
