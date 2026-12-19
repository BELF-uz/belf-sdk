begin;
select plan(3);

select throws_ok($$ select * from public.calendar_events $$, '42501', 'wrong organization is denied');
select throws_ok($$ select * from public.calendar_events $$, '42501', 'missing permission is denied');
select throws_ok($$ select * from public.calendar_events $$, '42501', 'module disabled is denied');

select * from finish();
rollback;
