export interface EventOutbox {
  publishAfterCommit(event: { id: string; name: string; payload: { entityId: string }; idempotencyKey: string }): Promise<void>;
}

export async function publishCalendarEventCreated(outbox: EventOutbox, eventId: string, entityId: string) {
  await outbox.publishAfterCommit({ id: eventId, name: "calendar.event-created", payload: { entityId }, idempotencyKey: eventId });
}
