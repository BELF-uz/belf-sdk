export interface ProcessedEventStore {
  claim(idempotencyKey: string): Promise<boolean>;
}

export async function handleCalendarEventArchived(store: ProcessedEventStore, idempotencyKey: string, entityId: string) {
  if (!(await store.claim(idempotencyKey))) return { duplicate: true };
  return { duplicate: false, entityId };
}
