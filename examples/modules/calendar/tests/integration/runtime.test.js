import assert from "node:assert/strict";
import test from "node:test";

import worker from "../../runtime/index.js";

function healthRequest() {
  return {
    protocolVersion: 1,
    messageId: "test-health",
    moduleId: "calendar",
    kind: "health",
    name: "calendar.health",
    timestamp: "2026-12-19T00:00:00Z",
    payload: {},
  };
}

function post(body) {
  return worker.fetch(
    new Request("https://module.invalid/", { method: "POST", body }),
  );
}

test("worker answers a Module Protocol v1 health envelope", async () => {
  const response = await post(JSON.stringify(healthRequest()));
  assert.equal(response.status, 200);
  const envelope = await response.json();
  assert.equal(envelope.protocolVersion, 1);
  assert.equal(envelope.messageId, "test-health:health");
  assert.equal(envelope.moduleId, "calendar");
  assert.equal(envelope.payload.status, "ok");
  assert.equal("organizationId" in envelope, false);
});

test("worker answers an undeclared command with a correlated error", async () => {
  const response = await post(
    JSON.stringify({
      ...healthRequest(),
      messageId: "test-command",
      organizationId: "org-1",
      deviceId: "device-1",
      kind: "command",
      name: "calendar.missing",
      idempotencyKey: "idem-1",
    }),
  );
  assert.equal(response.status, 200);
  const envelope = await response.json();
  assert.equal(envelope.kind, "error");
  assert.equal(envelope.messageId, "test-command");
  assert.equal(envelope.organizationId, "org-1");
  assert.equal(envelope.deviceId, "device-1");
  assert.equal(envelope.name, "calendar.unknown-command");
});

test("worker rejects other methods and malformed envelopes", async () => {
  const get = await worker.fetch(new Request("https://module.invalid/"));
  assert.equal(get.status, 405);
  assert.equal((await post("not json")).status, 400);
  assert.equal((await post(JSON.stringify({ protocolVersion: 2 }))).status, 400);
});
