begin;
select plan(3);

-- wrong organization context
select set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000099', true);
select set_config('belf.test.permissions', 'calendar.get-events', true);
select set_config('belf.test.module_enabled', 'true', true);
select throws_ok($$ select public.calendar_get_events('00000000-0000-0000-0000-000000000001') $$, '42501', 'wrong organization is denied');

-- missing permission context
select set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000001', true);
select set_config('belf.test.permissions', '', true);
select set_config('belf.test.module_enabled', 'true', true);
select throws_ok($$ select public.calendar_get_events('00000000-0000-0000-0000-000000000001') $$, '42501', 'missing permission is denied');

-- disabled module context
select set_config('belf.test.organization_id', '00000000-0000-0000-0000-000000000001', true);
select set_config('belf.test.permissions', 'calendar.get-events', true);
select set_config('belf.test.module_enabled', 'false', true);
select throws_ok($$ select public.calendar_get_events('00000000-0000-0000-0000-000000000001') $$, '42501', 'module disabled is denied');

select * from finish();
rollback;
