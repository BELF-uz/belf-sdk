# Execution profiles

A module may offer several deployment options under one immutable ID.
Use one nonempty `executionProfiles` list or the legacy `runtime` object.
Replace the entire legacy object, regenerate bindings, then rebuild the
registry. Keeping both declarations fails validation.

## Calendar example

Replace the `runtime` block in the [full example](manifest-v1.md#full-example)
with this fragment. The domain and image digest are illustrative. Supply
your own approved deployment targets and real module files before packaging.

```yaml
executionProfiles:
  - id: desktop
    kind: native-sidecar
    language: rust
    entrypoint: bin/calendar
    lifecycle: child-process
    transport: stdio
  - id: cloud
    kind: saas-service
    language: typescript
    entrypoint: service/index.js
    transport: https
    image: registry.example.com/belf/calendar@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
  - id: panel
    kind: web-extension
    language: typescript
    entrypoint: web/index.js
    transport: https
    origin: https://calendar.modules.example.com
```

## Choosing a profile

Use a unique lowercase kebab-case profile ID, a nonempty language and
a portable module-relative entrypoint. A profile ID is local to a module.
Declare at most one child-process profile using stdio. The native host
has no selector for competing child processes. System-service profiles
can coexist with a child process.

| Kind | Transport | Additional field |
| --- | --- | --- |
| native-sidecar | stdio | lifecycle set to child-process |
| native-sidecar | named-pipe or unix-socket | lifecycle set to system-service |
| saas-service | https | image with an immutable SHA-256 digest |
| web-extension | https | isolated HTTPS origin with the module ID as the first DNS label |

Omit fields belonging to other kinds. For a Windows service, change both
the lifecycle and transport together. A service is started by its platform,
outside the stdio process manager. An origin contains no path. The web
host must still check isolation against its own origin and deployment policy.
The SDK can validate a declaration without installing or running the target.

## Migration and troubleshooting

The registry sorts profiles by ID. A legacy native runtime becomes a stdio
child process. Other legacy runtimes retain their source kind in a
compatibility record. This record has no approved container image.
Do not use it to start a hosted service. New manifests must omit
`legacyRuntimeKind`. Keep pricing and subscription decisions in the host.

Run `belf module generate`, then `belf module check --format json`.
For `BELF-EXECUTION-PROFILE`, check the indicated list position, duplicate
IDs, transport pair and required fields. Schema errors may surface before
semantic diagnostics. Rebuild the registry with [the CLI](cli.md) and
compare the generated file with a fresh build before updating consumers.

## Reproducing the reference registry

The following snapshot covers the SDK execution-profile contract. It is
independent of the future commercial signing and lease conformance vectors.

- SDK commit `f76e9536c4f800a379da67b4dacbe09cb9acb952b7eb52af2aa2d8729f87aad7`
- Manifest schema SHA-256 `6fdeb0e4328df3853c1589932390f981a27edfb9d37e92f4d7523dd39a539e53`
- Example registry SHA-256 `55f6a99cce337333653d896d35a0dd7bb972c406e892bf25fa6544fa6302b53f`

In a clean checkout of that commit with LF line endings, from the repository root:

```sh
cargo run --locked -p belf-cli -- registry build --modules-dir examples/modules --output target/reference-registry.json
shasum -a 256 schemas/belf.module-v1.schema.json target/reference-registry.json
```

Compare the exact bytes before adapting the host. A registry built from
your own module set should have its own digest. The Calendar image and
origin illustrate the format only. A local self-test does not exercise a
remote service.
