import assert from "node:assert/strict";
import test from "node:test";

import { createCalendarApi } from "../api.js";

test("calendar API delegates requests to the host capability", async () => {
  const calls = [];
  const api = createCalendarApi({
    request(path, options) {
      calls.push({ path, options });
      return Promise.resolve({ ok: true });
    },
  });

  await api.request("/health", { method: "GET" });

  assert.deepEqual(calls, [
    { path: "/api/modules/calendar/health", options: { method: "GET" } },
  ]);
});
