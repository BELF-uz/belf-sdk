import type { CalendarListEventsInput, CalendarListEventsResult } from "../../contracts/generated/contracts.js";
import { executeCalendarListEvents } from "../../services/calendar-list-events-service.js";

export interface CalendarListEventsRouteContext {
  organizationId: string;
  actorId: string;
}

export interface CalendarListEventsRouteGuards {
  organization(request: unknown): Promise<CalendarListEventsRouteContext>;
  moduleEnabled(organizationId: string, moduleId: string): Promise<void>;
  permission(organizationId: string, actorId: string, permission: string): Promise<void>;
  contract(request: unknown, contractName: string): CalendarListEventsInput;
}

export function createCalendarListEventsRoute(guards: CalendarListEventsRouteGuards) {
  return async function listEventsRoute(request: unknown): Promise<CalendarListEventsResult> {
    const context = await guards.organization(request);
    await guards.moduleEnabled(context.organizationId, "calendar");
    await guards.permission(context.organizationId, context.actorId, "calendar.list-events");
    const validated = guards.contract(request, "CalendarListEventsInput");
    const input: CalendarListEventsInput = {
      ...validated,
      organizationId: context.organizationId,
    };
    return executeCalendarListEvents(input);
  };
}
