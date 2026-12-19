export async function BrokenPage() {
  const response = await fetch("/rest/v1/calendar_events");
  return window.supabase.from("calendar_events").select(response.status);
}

