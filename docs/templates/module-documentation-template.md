# <Module display name> module

> Replace angle-bracketed guidance with concrete module information. Keep every
> section so all BELF modules can be reviewed with the same structure.

## Overview

State the module's user outcome, bounded context, owners, and what is explicitly
outside its scope. Record the permanent module ID and explain any legacy display
name or URL alias.

## Identity and compatibility

- Module ID: `<module-id>`
- Current module version: `<semantic version>`
- Supported BELF Core range: `<semantic version requirement>`
- Module Protocol version: `1`
- Execution profiles: `<profile IDs with their kinds and languages>`
- Installed-client requirement: `<none, optional, or required; version and capabilities>`
- Owning team and operational contact: `<team>`

Explain why the ID is stable and list any compatibility constraints that are
not visible from the version fields alone.

## Architecture

Describe services, adapters, runtime processes, host capabilities, external
providers, and important state transitions. Keep domain logic in `services/`
and make the transport boundaries explicit. Include a short flow for the most
important command.

## Contracts and dependencies

List public commands, results, events, and error names. Link each dependency to
its declared version range and explain why synchronous contract access or an
event is appropriate. Confirm that no foreign implementation or table is used.

## Permissions and routes

For every route and RPC, record method/path or function, permission, input and
result contract, and sensitive failure behavior. Confirm the authorization
order: organization, enabled module, permission, contract, service.

## Events and jobs

Document published and subscribed events, ID-only payloads, outbox boundary,
idempotency storage, retry/dead-letter behavior, jobs, schedule time zone,
concurrency, and disable behavior.

## Data and personal data

List module-owned tables, functions, storage prefixes, core foreign keys,
retention, backup, and migration considerations. List every personal-data
category and explain export and deletion hooks. State explicitly that disabling
the module preserves data.

## Frontend

List registry routes, menus, entrypoint, required host/client capabilities,
unavailable states, legacy aliases, and shared UI dependencies. Confirm that
requests use `frontend/api.js`, CSS is module-namespaced, and `ru`/`en` keys are
in parity. Explain browser behavior when an installed client is absent.

## Testing

List service, contract, permission, event, job, database, frontend, integration,
compatibility, and packaging tests. Include the exact `tests.commands`, database
test environment, and release verification commands.

## Operations and lifecycle

Document enable/disable, runtime start/health/stop, installed-client handshake,
telemetry, alerts, resource limits, deployment, forward migrations, rollback,
incident isolation, package/signature verification, and support escalation.
