import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("calendar frontend delegates requests to its host capability", () => {
  const api = readFileSync(
    new URL("../../frontend/api.js", import.meta.url),
    "utf8",
  );

  assert.match(api, /hostApi\.request/);
  assert.match(api, /\/api\/modules\/calendar/);
  assert.doesNotMatch(api, /\bfetch\s*\(/);
});
