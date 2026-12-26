import { pathToFileURL } from "node:url";
import readline from "node:readline";

const MODULE_ID = "calendar";

// Module Protocol v1 omits absent optional fields such as `organizationId`,
// `deviceId`, and `idempotencyKey`; hosts reject `null` for them.
function envelope(fields) {
  return {
    protocolVersion: 1,
    moduleId: MODULE_ID,
    timestamp: new Date().toISOString(),
    ...fields,
  };
}

// The host waits for this message before it sends the first command.
export function readyMessage() {
  return envelope({
    messageId: "ready",
    kind: "health",
    name: "ready",
    payload: { status: "ready" },
  });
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

function healthRequest() {
  return envelope({
    messageId: "health-check",
    kind: "health",
    name: `${MODULE_ID}.health`,
    payload: {},
  });
}

function writeFrame(message) {
  process.stdout.write(`${JSON.stringify(message)}\n`);
}

async function main() {
  if (process.argv.includes("--self-test") || process.argv.includes("--health")) {
    const response = handleEnvelope(healthRequest());
    if (response.moduleId !== MODULE_ID || response.payload.status !== "ok") {
      throw new Error("runtime self-test failed");
    }
    writeFrame(response);
    return;
  }

  // `--stdio`: announce readiness, then answer one frame per input line.
  writeFrame(readyMessage());
  const input = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  for await (const line of input) {
    if (line.trim()) {
      writeFrame(handleEnvelope(JSON.parse(line)));
    }
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  await main();
}
