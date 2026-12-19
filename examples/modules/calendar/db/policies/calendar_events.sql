create policy "calendar_events_select" on public.calendar_events
for select to authenticated
using ((select core.module_access_allowed(organization_id, 'calendar', 'calendar.read')));

create policy "calendar_events_insert" on public.calendar_events
for insert to authenticated
with check ((select core.module_access_allowed(organization_id, 'calendar', 'calendar.read')));

create policy "calendar_events_update" on public.calendar_events
for update to authenticated
using ((select core.module_access_allowed(organization_id, 'calendar', 'calendar.read')))
with check ((select core.module_access_allowed(organization_id, 'calendar', 'calendar.read')));

create policy "calendar_events_delete" on public.calendar_events
for delete to authenticated
using ((select core.module_access_allowed(organization_id, 'calendar', 'calendar.read')));
