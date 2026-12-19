import assert from "node:assert/strict";
import test from "node:test";

import { handleEnvelope } from "../../runtime/index.js";

test("runtime exchanges a Module Protocol v1 health envelope", () => {
  const response = handleEnvelope({
    protocolVersion: 1,
    messageId: "test-health",
    moduleId: "calendar",
    organizationId: null,
    kind: "health",
    name: "calendar.health",
    timestamp: "2026-12-19T00:00:00Z",
    idempotencyKey: null,
    payload: {},
  });

  assert.equal(response.protocolVersion, 1);
  assert.equal(response.moduleId, "calendar");
  assert.equal(response.payload.status, "ok");
});
