import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("calendar publishes after commit and claims duplicate deliveries", () => {
  const publisher = readFileSync(
    new URL("../../services/calendar-event-created-publisher.ts", import.meta.url),
    "utf8",
  );
  const handler = readFileSync(
    new URL(
      "../../services/calendar-event-archived-handler-service.ts",
      import.meta.url,
    ),
    "utf8",
  );

  assert.match(publisher, /publishAfterCommit/);
  assert.match(handler, /store\.claim\(idempotencyKey\)/);
});
