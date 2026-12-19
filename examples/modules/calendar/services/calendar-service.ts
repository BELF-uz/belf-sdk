export interface CalendarServiceContext {
  organizationId: string;
  actorId: string;
}

export class CalendarService {
  readonly moduleId = "calendar";

  describe(context: CalendarServiceContext) {
    return {
      moduleId: this.moduleId,
      organizationId: context.organizationId,
    };
  }
}
