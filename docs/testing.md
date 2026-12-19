# Testing

Testing follows the same boundaries as production. A module is not considered
release-ready because its service unit tests pass; contracts, authorization,
events, database policy, frontend isolation, integration, and packaging each
need evidence.

## Required layers

Strict checking requires at least one test file in each active layer:

| Condition | Directory |
| --- | --- |
| Contract types, commands, or events exist | `tests/contracts/` |
| Routes or RPCs exist | `tests/permissions/` |
| Published or subscribed events exist | `tests/events/` |
| Every module | `tests/integration/` |
| Frontend exists | `frontend/tests/` |

Recognized test filenames contain `.test.` or `.spec.`, or end in `_test.go` or
`_test.rs`. Database tests live under `db/tests/` and are checked separately.

## Service tests

Test `services/` without Express, the host router, Supabase clients, native
bridges, or a live scheduler. Inject ports for persistence, time, outbox,
idempotency, and external providers. Cover domain outcomes, invalid state,
retry-safe behavior, and organization scoping.

These tests should demonstrate that the same service can be called from an HTTP
adapter, event adapter, or job adapter.

## Contract tests

Verify command input and result types, supported field mappings, semantic
version changes, generated binding compilation, and Module Protocol envelopes.
Events receive additional assertions:

- every field is a required ID or ID array;
- message and idempotency IDs are stable and valid;
- organization context is present;
- a non-ID data field is rejected.

Generated bindings are checked by content hash. Regeneration from identical
sources must be byte-for-byte stable.

## Permission tests

For every route and RPC, test the authorization order and at least:

- inaccessible or foreign organization;
- disabled module;
- missing permission;
- invalid contract after authorization;
- successful authorized request.

Assert that a denied request does not invoke the service and does not reveal
foreign data. Frontend menu state is irrelevant to these tests.

## Database tests

Every table policy and RPC has explicit denial tests containing the three
mandatory cases: wrong organization, missing permission, and disabled module.
Run them against disposable Postgres/Supabase using the actual `anon` and
`authenticated` roles plus reviewed core helpers.

Also test insert/update `WITH CHECK`, cross-organization key changes, deletes,
RPC grants, search paths, migration upgrades, and rollback-by-forward-fix. The
SDK's static SQL scan catches architectural patterns but does not execute SQL.

## Event and job tests

Cover outbox persistence in the publisher transaction, no event after rollback,
duplicate delivery, consumer idempotency, retry after a partial failure,
dead-letter behavior, and disabled-module dispatch. For jobs, cover schedule
resolution, stable run keys, concurrency, time zones, and client capability
absence where a native client is required.

## Frontend tests

Test pages with a fake host capability object. Assert that requests are scoped
through `frontend/api.js`, route and menu descriptors match the manifest, CSS is
namespaced, and `ru`/`en` keys remain in parity.

Host tests cover lazy loading, one module crashing without affecting another,
compatibility failure, disabled state, route collisions, sandbox messaging, and
the installation/upgrade state for a required client. Browser-only BELF remains
usable when that client is absent.

## Declared runtime commands

List commands in the manifest:

```yaml
tests:
  commands:
    - npm test
    - npm run typecheck
```

`belf module test` runs strict validation first and then executes commands in
order from the module root. It invokes an executable directly, so shell
operators work only when a shell is explicitly named. Missing tools and child
exit codes are reported accurately.

## SDK repository verification

For changes to `belf-sdk` itself:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The SDK suite includes naming, manifest, protocol, scaffolding, resource,
generation, registry, validation, runner, archive, CLI, and documentation tests.
Golden output tests protect language bindings and reproducibility.

## CI sequence

A module CI pipeline should run:

```bash
belf doctor
belf module generate
git diff --exit-code -- contracts/generated
belf module check --format json
belf module test
belf module package --output artifacts
```

Then apply database migrations to a disposable environment, execute database
tests, verify the package checksum, scan dependencies and artifacts, and pass
the package to the controlled signing/publishing stage.

## Release evidence

Retain module ID/version, SDK version, source commit, generated source hash,
registry hash, package SHA-256, test results, database test environment, scan
results, and approval identity. This evidence lets the host reproduce and audit
the exact artifact it loads.
