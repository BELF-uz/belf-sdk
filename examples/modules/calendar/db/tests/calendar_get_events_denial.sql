begin;
select plan(3);

select throws_ok($$ select public.calendar_get_events('00000000-0000-0000-0000-000000000001') $$, '42501', 'wrong organization is denied');
select throws_ok($$ select public.calendar_get_events('00000000-0000-0000-0000-000000000001') $$, '42501', 'missing permission is denied');
select throws_ok($$ select public.calendar_get_events('00000000-0000-0000-0000-000000000001') $$, '42501', 'module disabled is denied');

select * from finish();
rollback;
