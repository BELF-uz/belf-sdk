import { executeCalendarListEvents } from "../../services/calendar-list-events-service.js";

export function createCalendarListEventsRoute(guards: any) {
  return async function listEventsRoute(request: unknown) {
    const context = await guards.organization(request);
    await guards.moduleEnabled(context.organizationId, "calendar");
    await guards.permission(context.organizationId, context.actorId, "calendar.list-events");
    const input = guards.contract(request, "CalendarListEventsInput");
    return executeCalendarListEvents({ ...input, ...context });
  };
}
