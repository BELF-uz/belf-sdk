import koffi from 'koffi';
import { isAbsolute } from 'node:path';

export interface LeaseContext {
  kid: string;
  sec1: string;
  now: number;
  version: string;
  iss: string;
  aud: string;
  organizationId: string;
  deviceId: string;
  deviceKeyThumbprint: string;
  principal: { kind: string; id: string; assignmentVersion: number };
  module: string;
  packageDigest: string;
}

export type Result =
  | { code: 'Invalid' | 'Key' | 'Header' | 'Signature' | 'Time' | 'Binding'; claims?: never }
  | { code: 'Ok'; claims: {
      jti: string; expiresAt: number; permissions: string[]; limits: Record<string, number>;
    } };

const library = process.env.BELF_ENTITLEMENT_LIBRARY;
if (!library || !isAbsolute(library)) throw new Error('Set absolute BELF_ENTITLEMENT_LIBRARY');
const verify = koffi.load(library).func(
  'size_t belf_verify_lease_v1(const void *input, size_t len, _Out_ void *output, size_t capacity)'
);

export function verifyEntitlementLease(compact: string, context: LeaseContext): Result {
  if (!Number.isSafeInteger(context.now) || !Number.isSafeInteger(context.principal.assignmentVersion))
    return { code: 'Invalid' };
  const input = Buffer.from(JSON.stringify({ compact, context }));
  const output = Buffer.alloc(131072);
  const size = Number(verify(input, input.length, output, output.length));
  if (!size || size > output.length) return { code: 'Invalid' };
  return JSON.parse(output.toString('utf8', 0, size));
}
