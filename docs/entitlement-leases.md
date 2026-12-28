# Entitlement leases

## Integration status

This SDK revision describes module capabilities and execution profiles.
The [Rust verifier](../crates/belf-entitlement/README.md) is available for contract testing.
Production signing keys and enrollment are not configured.
There is no lease issuance or activation step in the Calendar walkthrough.

## Host responsibilities

1. Resolve the signed-in organization from host context.
2. Check access to the organization and whether the module is licensed
   and enabled there.
3. Check the actor or service permission and the operation policy.
4. Validate the request contract before invoking the service.

An installation, a registry entry and a successful package checksum each
answer a different question. None of them grants paid access. Keep plans,
prices, billing-provider identifiers and subscription state outside the
manifest. A missing compatible client should affect only the features that
require it. See the [security model](security.md).

## Before documenting offline access

For an integration that relies on a lease, obtain the released verifier,
its schema, supported key set and shared test vectors from the same approved
revision. Confirm the expected organization, device, module, artifact and
time window with the issuing host. Do not infer an offline allowance from
the package version or silently extend an expired grant.

A release handoff should record the full SDK commit, the fixture digest,
the exact tool versions and the results for every supported language.
Until those exist, use the host's documented online authorization flow
and keep features requiring verified offline grants unavailable.
