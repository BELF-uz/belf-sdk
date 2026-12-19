begin;
select plan(1);
select throws_ok($$ select public.calendar_get_events('00000000-0000-0000-0000-000000000001') $$, '42501', 'wrong organization is denied');
select * from finish();
rollback;

