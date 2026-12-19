import type { CalendarService } from "../../services/calendar-service.js";

export interface CalendarRouteGuards {
  organization(request: unknown): Promise<{ organizationId: string; actorId: string }>;
  moduleEnabled(organizationId: string, moduleId: "calendar"): Promise<void>;
  permission(organizationId: string, actorId: string, permission: string): Promise<void>;
  contract<T>(request: unknown, contract: string): T;
}

export function createCalendarHttpAdapter(
  service: CalendarService,
  guards: CalendarRouteGuards,
) {
  return { service, guards };
}
