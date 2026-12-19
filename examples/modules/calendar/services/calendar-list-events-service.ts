import type { CalendarListEventsInput, CalendarListEventsResult } from "../contracts/generated/contracts.js";

export async function executeCalendarListEvents(input: CalendarListEventsInput): Promise<CalendarListEventsResult> {
  void input;
  return { entityIds: [] };
}
