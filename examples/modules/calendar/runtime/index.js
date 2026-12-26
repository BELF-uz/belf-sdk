// The module's worker. BELF SaaS runs it in Cloudflare Workers for Platforms
// and self-hosted installations run it in workerd, so it uses Web APIs only:
// no `node:` imports, no file system and no process.
//
// The host sends one Module Protocol v1 envelope per POST request and expects
// the result or error envelope as the JSON response.

const MODULE_ID = "calendar";

// Absent optional members such as `organizationId`, `deviceId`, and
// `idempotencyKey` are omitted; hosts reject `null` for them.
function envelope(fields) {
  return {
    protocolVersion: 1,
    moduleId: MODULE_ID,
    timestamp: new Date().toISOString(),
    ...fields,
  };
}

export function handleEnvelope(request) {
  if (request?.protocolVersion !== 1 || request?.moduleId !== MODULE_ID) {
    throw new Error(`runtime accepts Module Protocol v1 envelopes for ${MODULE_ID}`);
  }
  if (request.kind === "health") {
    return envelope({
      messageId: `${request.messageId}:health`,
      kind: "health",
      name: `${MODULE_ID}.health`,
      payload: { status: "ok" },
    });
  }
  if (request.kind === "command") {
    // The contract declares no commands yet. Every command gets an error that
    // reuses its messageId and organization/device context.
    const context = {};
    if (request.organizationId !== undefined) context.organizationId = request.organizationId;
    if (request.deviceId !== undefined) context.deviceId = request.deviceId;
    return envelope({
      messageId: request.messageId,
      ...context,
      kind: "error",
      name: `${MODULE_ID}.unknown-command`,
      payload: { command: request.name },
    });
  }
  throw new Error(`runtime does not accept ${request.kind} messages`);
}

function json(value, status = 200) {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "content-type": "application/json" },
  });
}

export default {
  async fetch(request) {
    if (request.method !== "POST") {
      return new Response(null, { status: 405, headers: { allow: "POST" } });
    }
    let envelope;
    try {
      envelope = await request.json();
    } catch {
      return json({ error: "expected a JSON Module Protocol v1 envelope" }, 400);
    }
    try {
      return json(handleEnvelope(envelope));
    } catch (error) {
      return json({ error: error.message }, 400);
    }
  },
};
