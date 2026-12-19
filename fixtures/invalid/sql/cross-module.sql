select calendar_events.id
from public.calendar_events
join public.messaging_messages on messaging_messages.id = calendar_events.id;

alter table public.calendar_events
add column message_id uuid references public.messaging_messages(id);

