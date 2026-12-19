import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("calendar contract owns commands and ID-only events", () => {
  const contract = JSON.parse(
    readFileSync(new URL("../../contracts/module.contract.json", import.meta.url)),
  );

  assert.equal(contract.moduleId, "calendar");
  assert.equal(contract.commands[0].id, "calendar.list-events");
  assert.deepEqual(
    Object.keys(contract.types.EventCreatedPayload.fields),
    ["entityId"],
  );
  assert.equal(contract.types.EventCreatedPayload.fields.entityId.type, "id");
});
