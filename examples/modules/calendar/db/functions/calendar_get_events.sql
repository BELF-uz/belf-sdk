create or replace function public.calendar_get_events(p_organization_id uuid)
returns jsonb
language plpgsql
security invoker
set search_path = ''
as $function$
begin
  perform core.assert_module_access(p_organization_id, 'calendar', 'calendar.get-events');
  return jsonb_build_object('ids', jsonb_build_array());
end;
$function$;

revoke all on function public.calendar_get_events(uuid) from public, anon;
grant execute on function public.calendar_get_events(uuid) to authenticated;
