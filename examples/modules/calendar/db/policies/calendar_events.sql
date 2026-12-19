create policy "calendar_events_select" on public.calendar_events
for select to authenticated
using ((select core.module_access_allowed(organization_id, 'calendar', 'calendar.read')));
