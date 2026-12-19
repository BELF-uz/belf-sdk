import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

test("calendar route keeps the required authorization order", () => {
  const manifest = readFileSync(
    new URL("../../belf.module.yaml", import.meta.url),
    "utf8",
  );
  const organization = manifest.indexOf("  - organization");
  const moduleEnabled = manifest.indexOf("  - module", organization);
  const permission = manifest.indexOf("  - permission", moduleEnabled);
  const contract = manifest.indexOf("  - contract", permission);

  assert.ok(organization >= 0);
  assert.ok(organization < moduleEnabled);
  assert.ok(moduleEnabled < permission);
  assert.ok(permission < contract);
});
