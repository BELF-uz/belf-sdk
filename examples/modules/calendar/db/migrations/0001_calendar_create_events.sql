-- Forward-only, module-owned migration.
begin;

create table public.calendar_events (
  id uuid primary key,
  organization_id uuid not null references core.organizations(id),
  created_at timestamptz not null default now()
);

alter table public.calendar_events enable row level security;
revoke all on table public.calendar_events from anon, authenticated;
grant select, insert, update, delete on table public.calendar_events to authenticated;

commit;
