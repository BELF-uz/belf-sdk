import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

process.chdir(fileURLToPath(new URL('../', import.meta.url)));
const {cases} = JSON.parse(readFileSync('fixtures/security/v1/lease-vectors.json'));
const ids = cases.map(c => c.id).sort();
assert(ids.length > 0 && new Set(ids).size === ids.length && cases.some(c => c.expected === 'Ok'));
const run = (name, args, cwd = '.') => execFileSync(name, args, {cwd, encoding: 'utf8'});
run('cargo', ['build', '--locked', '-p', 'belf-entitlement-ffi']);
const dir = resolve(process.env.CARGO_TARGET_DIR || 'target', 'debug');
const lib = {darwin:'libbelf_entitlement_ffi.dylib',linux:'libbelf_entitlement_ffi.so',win32:'belf_entitlement_ffi.dll'};
process.env.BELF_ENTITLEMENT_LIBRARY = resolve(dir, lib[process.platform]);
process.env.CGO_LDFLAGS = '"-L' + dir + '"';
process.env.LD_LIBRARY_PATH = dir;
process.env.DYLD_LIBRARY_PATH = dir;
const ts = 'bindings/typescript/entitlements';
run('npm', ['run','check'], ts);
for (const [name, args, cwd] of [
  ['npm', ['test'], ts],
  ['go', ['test', '-count=1', '-v'], 'bindings/go/entitlements'],
  ['dotnet', ['run'], 'bindings/csharp/Belf.Sdk.Entitlements.Tests'],
]) {
  const result = run(name, args, cwd);
  const seen = [...result.matchAll(/^(?:# )?VECTOR (\S+)\r?$/gm)].map(m => m[1]).sort();
  assert.deepEqual(seen, ids, name + ': incomplete vector coverage');
  console.log(name, seen.length, 'vectors passed');
}
