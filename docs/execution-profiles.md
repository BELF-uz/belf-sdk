# Execution profiles

A module may offer several deployment options under one immutable ID.
Use one nonempty `executionProfiles` list or the legacy `runtime` object.
Replace the entire legacy object, regenerate bindings, then rebuild the
registry. Keeping both declarations fails validation.

## Calendar example

Replace the `runtime` block in the [full example](manifest-v1.md#full-example)
with this fragment. Ship the files it names in the package before packaging.

```yaml
executionProfiles:
  - id: desktop
    kind: native-sidecar
    language: rust
    platforms:
      linux-x64: bin/linux-x64/calendar
      osx-arm64: bin/osx-arm64/calendar
      win-x64: bin/win-x64/calendar.exe
    lifecycle: child-process
    transport: stdio
  - id: cloud
    kind: worker
    language: typescript
    entrypoint: service/index.js
    transport: https
  - id: panel
    kind: web-extension
    language: typescript
    entrypoint: web/index.js
    transport: https
```

## Choosing a profile

Use a unique lowercase kebab-case profile ID, a nonempty language and
portable module-relative paths. A profile ID is local to a module.

| Kind | Runs on | Transport | Files |
| --- | --- | --- | --- |
| worker | SaaS (Workers for Platforms) and self-hosted (`workerd`) | https | `entrypoint` ending in `.js`, `.mjs` or `.wasm` |
| saas-service | a container BELF CI builds | https | `entrypoint` and `dockerfile` |
| web-extension | a sandboxed iframe | https | `entrypoint` of the UI |
| native-sidecar | BELF Client on the employee computer | stdio with `lifecycle: child-process`, or named-pipe/unix-socket with `lifecycle: system-service` | `entrypoint` or `platforms` |

Server code is a `worker` by default. A worker bundle is uploaded as packaged
and runs in an isolate, so it starts quickly and costs nothing while idle.
TypeScript and JavaScript produce `.js` directly, and `belf module new
--preset backend` scaffolds such a worker. Rust and Go (through TinyGo) can
compile to `.wasm`, which the host runs through its own JavaScript shim; that
host-to-WASM interface is not defined yet, so WASM workers are not ready for
production. Python and C# WebAssembly builds are previews.

Use `saas-service` only when a worker cannot serve the module, for example
for a long-running process, a native library or more memory than an isolate
has. Point `dockerfile` at a Dockerfile inside the package. BELF CI builds and
pins the image from the reviewed package, so a manifest never names an image.
Each always-on instance is a running cost, so a service needs approval.

```yaml
  - id: reports
    kind: saas-service
    language: python
    entrypoint: service/main.py
    dockerfile: service/Dockerfile
    transport: https
```

A web extension's isolated origin is assigned by the host on a registrable
domain separate from the BELF application. A manifest never names an origin.

A native sidecar declares exactly one of:

- `platforms`, for languages that compile per platform (Rust, Go, C# Native
  AOT). Keys are `linux-arm64`, `linux-x64`, `osx-arm64`, `osx-x64`,
  `win-arm64` and `win-x64`; values are exact paths, `.exe` included. BELF
  Client starts only the executable for its own platform. On a platform
  without an entry the module is unavailable rather than failing.
- `entrypoint`, for a file that runs everywhere under a runtime the host
  provides, such as a JAR, a Python script or a framework-dependent .NET
  assembly. The host picks `java -jar`, `python3` or `dotnet` from the
  extension; see [launchers](native-module-runtime.md#launchers). An
  extension-neutral entrypoint resolves with `.exe` on Windows.

Declare at most one child-process profile using stdio. The native host
has no selector for competing child processes. System-service profiles
can coexist with a child process. A service is started by its platform,
outside the stdio process manager. Omit fields belonging to other kinds.
The SDK can validate a declaration without installing or running the target.

## Migration and troubleshooting

The registry has `schemaVersion: 2` and sorts profiles by ID. A legacy
runtime becomes one profile with the ID `legacy`:

| Legacy `runtime.kind` | Profile kind |
| --- | --- |
| `node`, `wasm` | `worker` |
| `native` | `native-sidecar`, stdio child process |
| `remote` | `saas-service` without a Dockerfile |

Except for `native`, the source kind is kept as `legacyRuntimeKind`, a
compatibility record that approves no deployment. New manifests must omit
`legacyRuntimeKind`. `belf-module-host` reads registries of version 1 and 2.
Keep pricing and subscription decisions in the host.

Run `belf module generate`, then `belf module check --format json`.
For `BELF-EXECUTION-PROFILE`, check the indicated list position, duplicate
IDs, transport pair and required fields. Schema errors may surface before
semantic diagnostics. Rebuild the registry with [the CLI](cli.md) and
compare the generated file with a fresh build before updating consumers.

## Reproducing the reference registry

The following snapshot covers the SDK execution-profile contract. It is
independent of the [lease conformance handoff](entitlement-leases.md#conformance-handoff).

- SDK commit `c307aac6b70dcef2e3d823345a5ab49b07819f3d4ee5fc3afbecf545108b7171`
- Manifest schema SHA-256 `35570a53d908601efbc99d0f0adaf72e7d16925e5cdc5e23f8e5f50aaf515ece`
- Example registry SHA-256 `60879cae16099d2e152bcc80be185b0809874d8af775c89c15f7ed6709789664`

In a clean checkout of that commit with LF line endings, from the repository root:

```sh
cargo run --locked -p belf-cli -- registry build --modules-dir examples/modules --output target/reference-registry.json
shasum -a 256 schemas/belf.module-v1.schema.json target/reference-registry.json
```

Compare the exact bytes before adapting the host. A registry built from
your own module set should have its own digest. A local self-test does not
exercise a worker or a hosted service.
