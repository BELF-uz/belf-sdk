import { pathToFileURL } from "node:url";
import readline from "node:readline";

export function handleEnvelope(envelope) {
  if (envelope?.protocolVersion !== 1 || envelope?.kind !== "health") {
    throw new Error("runtime accepts a Module Protocol v1 health request");
  }
  return {
    protocolVersion: 1,
    messageId: `${envelope.messageId}:result`,
    moduleId: "calendar",
    organizationId: null,
    kind: "health",
    name: "calendar.health",
    timestamp: new Date().toISOString(),
    idempotencyKey: null,
    payload: { status: "ok" },
  };
}

function healthRequest() {
  return {
    protocolVersion: 1,
    messageId: "health-check",
    moduleId: "calendar",
    organizationId: null,
    kind: "health",
    name: "calendar.health",
    timestamp: new Date().toISOString(),
    idempotencyKey: null,
    payload: {},
  };
}

async function main() {
  if (process.argv.includes("--self-test") || process.argv.includes("--health")) {
    const response = handleEnvelope(healthRequest());
    if (response.moduleId !== "calendar" || response.payload.status !== "ok") {
      throw new Error("runtime self-test failed");
    }
    process.stdout.write(`${JSON.stringify(response)}\n`);
    return;
  }

  const input = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  for await (const line of input) {
    if (line.trim()) {
      process.stdout.write(`${JSON.stringify(handleEnvelope(JSON.parse(line)))}\n`);
    }
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  await main();
}
