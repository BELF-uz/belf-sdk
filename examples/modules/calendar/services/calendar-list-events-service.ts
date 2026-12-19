export interface CalendarListEventsInput {
  organizationId: string;
  actorId: string;
}

export async function executeCalendarListEvents(input: CalendarListEventsInput) {
  return { moduleId: "calendar", organizationId: input.organizationId };
}
