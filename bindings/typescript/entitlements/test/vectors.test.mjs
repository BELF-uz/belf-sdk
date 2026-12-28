import { verifyEntitlementLease } from '../src/index.ts';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import test from 'node:test';
const load = name => JSON.parse(readFileSync(new URL('../../../../fixtures/security/v1/'+name+'.json', import.meta.url)));
const {kid,sec1,now,version,cases} = load('lease-vectors');
const {iss,aud,organizationId,deviceId,deviceKeyThumbprint,principal,modules} = load('entitlement-lease');
const context = {kid,sec1,now,version,iss,aud,organizationId,deviceId,deviceKeyThumbprint,principal,module:modules[0].id,packageDigest:modules[0].packageDigest};
for (const {id, compact, expected} of cases) test(id, () => {
  const r = verifyEntitlementLease(compact, context);
  assert.equal(r.code,expected);
  if (r.code === 'Ok') {
    assert.deepEqual(r.claims.permissions, modules[0].permissions);
    assert.equal(verifyEntitlementLease(compact,{...context,now: r.claims.expiresAt}).code,'Time');
  } else assert.equal(r.claims, undefined);
  console.log('VECTOR '+id);
});
