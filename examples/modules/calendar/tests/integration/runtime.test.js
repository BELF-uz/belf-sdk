import assert from "node:assert/strict";
import test from "node:test";

import { handleEnvelope, readyMessage } from "../../runtime/index.js";

test("runtime announces readiness without null optional fields", () => {
  const ready = readyMessage();

  assert.equal(ready.kind, "health");
  assert.equal(ready.name, "ready");
  assert.equal(ready.payload.status, "ready");
  assert.equal("organizationId" in ready, false);
  assert.equal("deviceId" in ready, false);
  assert.equal("idempotencyKey" in ready, false);
});

test("runtime exchanges a Module Protocol v1 health envelope", () => {
  const response = handleEnvelope({
    protocolVersion: 1,
    messageId: "test-health",
    moduleId: "calendar",
    kind: "health",
    name: "calendar.health",
    timestamp: "2026-12-19T00:00:00Z",
    payload: {},
  });

  assert.equal(response.protocolVersion, 1);
  assert.equal(response.moduleId, "calendar");
  assert.equal(response.payload.status, "ok");
});

test("runtime answers an undeclared command with a correlated error", () => {
  const response = handleEnvelope({
    protocolVersion: 1,
    messageId: "test-command",
    moduleId: "calendar",
    organizationId: "org-1",
    deviceId: "device-1",
    kind: "command",
    name: "calendar.missing",
    timestamp: "2026-12-19T00:00:00Z",
    idempotencyKey: "idem-1",
    payload: {},
  });

  assert.equal(response.kind, "error");
  assert.equal(response.messageId, "test-command");
  assert.equal(response.organizationId, "org-1");
  assert.equal(response.deviceId, "device-1");
  assert.equal(response.name, "calendar.unknown-command");
});
