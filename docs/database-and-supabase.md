# Database and Supabase

BELF modules share a Postgres/Supabase deployment without sharing ownership.
Namespacing, RLS, explicit grants, contract calls, and negative tests keep a
module from becoming coupled to another module's schema.

## Ownership rules

- A table, view, function, policy file, and migration belongs to one module.
- SQL names start with the SQL-safe module ID plus `_`.
- Foreign keys may target BELF Core tables such as organizations or identities.
- A foreign module entity is stored as an opaque ID without a foreign key.
- Cross-module `JOIN` and foreign-key declarations are rejected.
- Reads of foreign data go through an authorized generated contract client.
- Migrations move forward; destructive reverse migrations are not shipped.

For `employee-monitoring`, the SQL prefix is `employee_monitoring_`; the module
may own `employee_monitoring_sessions` but not `monitoring_sessions` or a table
owned by another module.

## Generated table baseline

`belf module add migration create-events` generates a baseline like:

```sql
begin;

create table public.calendar_events (
  id uuid primary key,
  organization_id uuid not null references core.organizations(id),
  created_at timestamptz not null default now()
);

alter table public.calendar_events enable row level security;
revoke all on table public.calendar_events from anon, authenticated;
grant select on table public.calendar_events to authenticated;

commit;
```

Adapt columns and constraints to the domain, but retain organization ownership,
RLS, and explicit grants. The generated baseline is deliberately read-only: a
generic read permission must never authorize inserts, updates, or deletes.
Enabling RLS without policies denies access; policies then grant only authorized
rows and operations.

## RLS policies

Generated policies call a core guard with organization, module ID, and
permission. The baseline creates only a `SELECT` policy:

```sql
create policy "calendar_events_select" on public.calendar_events
for select to authenticated
using ((select core.module_access_allowed(
  organization_id, 'calendar', 'calendar.read'
)));
```

Add a separate namespaced permission, grant, policy, adapter, and denial tests
for each required write operation. An update policy needs both `USING` and
`WITH CHECK`: the first controls which existing row can be selected for update,
and the second controls the resulting row. Never reuse a read permission for a
write policy.

Do not use deprecated `auth.role()` checks. Target Postgres roles explicitly and
put organization/module/permission logic in reviewed core helpers. The SDK
flags `auth.role()` in module SQL.

Supabase references:

- [Row Level Security](https://supabase.com/docs/guides/database/postgres/row-level-security)
- [Database functions](https://supabase.com/docs/guides/database/functions)
- [Securing the API](https://supabase.com/docs/guides/database/hardening-data-api)

## RPC functions

Generated RPCs use caller privileges:

```sql
create or replace function public.calendar_get_events(
  p_organization_id uuid
)
returns jsonb
language plpgsql
security invoker
set search_path = ''
as $function$
begin
  perform core.assert_module_access(
    p_organization_id,
    'calendar',
    'calendar.get-events'
  );
  return jsonb_build_object('ids', jsonb_build_array());
end;
$function$;

revoke all on function public.calendar_get_events(uuid) from public, anon;
grant execute on function public.calendar_get_events(uuid) to authenticated;
```

Keep `SECURITY INVOKER` unless a separately reviewed core function has a
documented reason for definer rights. Set a safe search path, fully qualify
objects, revoke default `PUBLIC` execution, and grant only intended roles.

## Denial tests

Every module table policy and RPC has three mandatory negative cases:

1. an actor from another organization is denied;
2. an actor without the declared permission is denied;
3. an actor in an organization where the module is disabled is denied.

Generated pgTAP-style files under `db/tests/` name all three cases. Replace the
baseline setup with real fixtures. Each generated case resets organization,
permission, and module-enabled context so one earlier denial cannot make a later
case pass for the wrong reason. Verify both read and write behavior. Positive
tests are also valuable, but they do not replace denial coverage.

## Migrations

Migration filenames are monotonic and module-owned:

```text
0001_calendar_create_events.sql
0002_calendar_add_event_index.sql
```

One file changes one module's objects. A module migration does not alter or drop
another module's table. Rollback is operational: deploy a forward repair,
disable the module, or restore from a controlled backup. Do not place `DROP`,
`TRUNCATE`, or bulk deletion in a forward module migration.

Coordinate large table changes with the host deployment: use additive columns,
backfill in bounded batches, dual-read or dual-write only for a measured
transition, switch consumers, and remove obsolete data in a later governed
release.

## Storage

Module storage begins with `modules/<id>/`, for example
`modules/calendar/exports/...`. The host applies organization and permission
checks to object paths and signed URL creation. A manifest prefix is ownership
metadata, not an authorization policy by itself.

Do not store raw secrets or reusable service credentials in module storage.
Apply retention and deletion to personal-data objects through the declared
lifecycle hooks.

## Personal data

Declare categories and fields in the manifest. Export and deletion hooks should
cover database rows, storage objects, derived indexes, and queued work. Events
carry only IDs, reducing copied personal data that must be found later.

Module disablement preserves data. A separate authorized deletion workflow
records the subject, scope, legal basis, actor, start time, outcome, and any
retention exception.

## Local and CI validation

`belf module check` performs static SQL checks: ownership references, migration
naming and destructive statements, RLS enablement, policy-file presence,
invoker functions, grants, and denial-test text. It does not start Postgres or
execute SQL.

The host CI environment must still apply migrations to a disposable
Supabase/Postgres database, run policy/RPC tests as the real roles, inspect query
plans for critical paths, and verify upgrades from the oldest supported module
version. Static and database-executed checks cover different failure classes.
