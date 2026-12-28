# CLI reference

The `belf` binary is a Rust command-line tool for module creation, generation,
validation, testing, registry construction, and packaging.

Build it from the SDK repository:

```bash
cargo build --release -p belf-cli
./target/release/belf --help
```

All module paths default to the current directory unless the command documents
another default.

## Commands

```text
belf module new <id> [--preset <preset>] [--language <language>] [--in-place]
belf module add <kind> <name> [--path <module>]
belf module generate [path]
belf module validate [path] [--format human|json]
belf module check [path] [--format human|json]
belf module test [path]
belf module package [path] [--output <directory>]
belf package verify --artifact <archive> --metadata <envelopes.json> --keys <trusted.json>
belf registry build --modules-dir <directory> --output <file>
belf doctor
```

## `belf module new`

Creates the fixed directory structure, canonical manifest, empty contract, a
uniform `docs/MODULE.md`, and preset-specific source files. By default it creates
`<current-directory>/<id>`. `--in-place` requires the current destination to be
empty.

Presets, their languages and the execution profile the manifest declares:

| Preset | Language | Profile | Frontend |
| --- | --- | --- | --- |
| `fullstack` | TypeScript | `server`: `worker`, `runtime/index.js` | yes |
| `backend` | TypeScript | `server`: `worker`, `runtime/index.js` | no |
| `frontend` | TypeScript | `server`: `worker`, `runtime/index.js` | yes |
| `native` | C# (default), Rust, Go, Python, Java, Kotlin | `desktop`: `native-sidecar`, stdio child process | no |
| `wasm` | Rust | `server`: `worker`, `dist/<id>.wasm` | no |
| `integration` | JSON descriptor | legacy `runtime` of kind `remote` | no |

The TypeScript worker in `runtime/index.js` default-exports a `fetch` handler
that takes one Module Protocol v1 envelope per `POST` and answers with the
result envelope. It uses Web APIs only, because SaaS runs it in Workers for
Platforms and self-hosted installations in `workerd`; `npm test` exercises it
through `fetch` under Node.js. An integration describes a service BELF does
not host, so it keeps the legacy `runtime`.

Use [execution profiles](execution-profiles.md) to describe deployment after scaffolding. This CLI uses `--preset` for creation.

`--language` selects one of the preset's languages; without it the default is
used. An unsupported combination fails before files are written and the error
lists the languages the preset supports.

Each native language declares how the host starts the module. Rust and Go
build a single executable at `bin/<id>`, which `belf module package` stores with
execute permission. C#, Python, Java, and Kotlin run under a runtime the host
provides:

| Language | Entrypoint | Host runs | Project files | Declared test commands |
| --- | --- | --- | --- | --- |
| C# | `bin/Belf.<Id>.Module.dll` | `dotnet <entrypoint>` | `Belf.<Id>.Module.csproj`, `Program.cs` | `dotnet build`, then the runtime self-test |
| Rust | `bin/<id>` | the entrypoint | `Cargo.toml`, `runtime/lib.rs`, `runtime/main.rs` | `cargo test`, the runtime self-test, then `cargo install` into `bin/` |
| Go | `bin/<id>` | the entrypoint | `go.mod`, `runtime/main.go` | `go vet`, `go test`, `go build -o bin/<id>`, then the runtime self-test |
| Python | `runtime/main.py` | `python3 <entrypoint>` | `pyproject.toml`, `runtime/main.py` | `unittest` discovery of `*_test.py`, then the runtime self-test |
| Java | `bin/<id>.jar` | `java -jar <entrypoint>` | `pom.xml`, `runtime/Main.java` | `mvn verify`, which tests and builds the jar, then the runtime self-test |
| Kotlin | `bin/<id>.jar` | `java -jar <entrypoint>` | `pom.xml`, `runtime/Main.kt` | `mvn verify`, which tests and builds the jar, then the runtime self-test |

Python 3.10 or later and Java 21 or later are required. The Python scaffold uses
only the standard library. The Java jar bundles its dependencies (Jackson for
the protocol runtime). The Kotlin jar bundles the Kotlin standard library and
kotlinx.serialization; Maven downloads the Kotlin compiler, so `kotlinc` is not
needed.

Maven downloads plugins and dependencies into `~/.m2` on the first build, so the
first `belf module test` of a Java or Kotlin module needs network access, or a
mirror configured in `~/.m2/settings.xml`. To prepare a machine that builds
offline, run `mvn dependency:go-offline` once in the module; later builds use
the local repository.

On Windows, a declared test command whose program is `python3` runs under
`python3`, `py -3`, or `python`, whichever answers first; `belf doctor` reports
which one it found. A host follows the same order to start a Python module.

Python imports modules by file name and a public Java class must match its file
name, so these languages name source files differently; Kotlin follows Java. `belf module add route
list-invoices` in `billing-sync` writes
`adapters/http/billing_sync_list_invoices_route.py` in Python and
`adapters/http/BillingSyncListInvoicesRoute.java` in Java (`.kt` in Kotlin), and records that
path in the manifest. Each Python test layer is a package with an
`__init__.py`, which `unittest` discovery requires.

Rust compiles only the files declared with `mod`, so `belf module add` appends a
`#[path = "..."] pub mod ...;` declaration to `runtime/lib.rs` for each Rust file
it creates. Cargo runs each `tests/<layer>/main.rs` as a test target. Go needs no
registration: each directory is a package, and `go test ./...` runs every
`*_test.go` file.

Examples:

```bash
belf module new calendar
belf module new employee-monitoring --preset native
belf module new billing-sync --preset native --language rust
belf module new payroll-export --preset native --language go
belf module new risk-scoring --preset native --language python
belf module new ledger-sync --preset native --language java
belf module new fleet-tracking --preset native --language kotlin
mkdir audit-export && cd audit-export
belf module new audit-export --preset integration --in-place
```

## `belf module add`

Supported kinds are `route`, `permission`, `event`, `handler`, `job`,
`migration`, `rpc`, `page`, and `translation`. Source files for `route`,
`event`, `handler`, and `job` are written in the module's runtime language:
TypeScript, C#, Rust, Go, Python, Java, or Kotlin. WASM and JSON integration
modules accept only the kinds that write no source code.

```bash
belf module add route list-events
belf module add event event-created
belf module add handler event-archived
belf module add migration create-events
belf module add rpc get-events
belf module add page overview
belf module add translation status-active
```

Names use lowercase kebab-case segments. A cross-module handler uses
`<dependency-id>.<event-name>` and succeeds only when the dependency is present
in `dependsOn`. Generation refuses collisions and unsafe paths before changing
files. Manifest, contract, and generated files are planned and committed as one
operation; user-owned service files are never overwritten.

Resource effects:

| Kind | Primary effects |
| --- | --- |
| `route` | Permission, route metadata, command input/result contract, service, adapter. |
| `permission` | Namespaced manifest permission. |
| `event` | ID-only contract payload, manifest publication, publisher service. |
| `handler` | Idempotent subscription, service, event adapter. |
| `job` | Manifest schedule, service, job adapter. |
| `migration` | Monotonic forward-only SQL; `create-*` also creates table policy and denial test. |
| `rpc` | Permission, manifest RPC, `SECURITY INVOKER` SQL, denial test. |
| `page` | Frontend route, menu item, page, and `ru`/`en` text. |
| `translation` | Matching keys in Russian and English JSON files. |

## `belf module generate`

Validates the manifest and canonical contract, then generates TypeScript, C#,
Rust, Go, Python, Java, and Kotlin bindings plus `generation.json`. Output is
deterministic and may be regenerated at any time.

Generated names keep the contract's JSON names. A field named after a language
keyword keeps its JSON name too: Java and Python suffix the identifier with `_`
(`class_`), with `@JsonProperty("class")` in Java, and Kotlin quotes it in
backticks.

```bash
belf module generate
```

Run this after any manifest or contract change. Strict checking reports stale
or modified output as `BELF-GENERATED-HASH`.

## `belf module validate`

Performs the source-boundary checks suitable while authoring:

```bash
belf module validate
belf module validate ./modules/calendar --format json
```

It checks structure, identity, manifest and contract semantics, import and SQL
ownership, authorization order, events, personal-data hooks, and frontend
isolation. Human output is the default. JSON output serializes
`{"diagnostics": [...]}` for CI and editors. Any error returns a non-zero exit.

## `belf module check`

Adds release-level checks for uniform documentation, active test layers,
database denial coverage, and generated file hashes:

```bash
belf module check
belf module check --format json
```

Testing and packaging call this strict level internally, so bypassing it in a
release script does not bypass the gate.

## `belf module test`

After strict checking, runs `tests.commands` in order with the module root as
the working directory:

```bash
belf module test
```

The runner parses each command into an executable and arguments without an
implicit shell. Quotes and escapes are supported. To use shell syntax, declare
the shell explicitly, for example `sh -c 'command-a && command-b'`. A missing
executable has a dedicated error. A failed command stops the sequence and its
numeric exit code is returned by `belf` when it fits the platform exit-code
range.

## `belf module package`

Runs strict checking and writes `<id>-<version>.belf.zip`:

```bash
belf module package
belf module package . --output artifacts
```

Relative output directories must remain below the module root; the default is
`dist`. Absolute output directories are accepted. The archive has sorted
entries, a fixed ZIP timestamp, stored compression, fixed file permissions, a
generated `module.json` identity marker and `SHA256SUMS`. Symlinks, unsafe
paths, and reserved marker or checksum paths are rejected.
See [Packaging and publishing](packaging-and-publishing.md).

## `belf registry build`

Discovers immediate subdirectories containing `belf.module.yaml`, validates
their manifests and contracts, validates the dependency graph, and writes
sorted JSON with normalized `executionProfiles` per module.

```bash
belf registry build --modules-dir ./modules --output ./generated/modules.json
```

The command rejects duplicate IDs, symlinked module directories, missing or
incompatible dependencies, and dependency cycles. Hosts load this file rather
than maintaining handwritten module lists. The registry has `schemaVersion: 2`
and lists each module's `executionProfiles`, sorted by ID; a legacy `runtime`
appears as one `legacy` profile. `belf-module-host` also reads version 1
registries, which carry `runtime`.

## `belf doctor`

Reports availability and version output for `cargo`, `rustc`, `node`, `npm`,
`dotnet`, `go`, `python3`, `java`, and `mvn`:

```bash
belf doctor
```

The command is informational and reports optional tools as `missing`; it does
not install or modify a toolchain.

## Exit behavior

- `0`: command completed successfully;
- `1`: validation, configuration, I/O, missing-tool, generation, registry, or
  package failure;
- child code: `module test` propagates a representable non-zero child exit code.

Use the stable codes in [Diagnostic codes](reference/diagnostic-codes.md) rather
than parsing English diagnostic messages.

## `belf package verify`

On a Unix release runner, pass three regular files without symlinks or
parent traversal. Supply the [trusted target and public keys](packaging-and-publishing.md#promotion-inputs)
from host configuration. The metadata file contains detached compact JWS
strings. Success prints the verified digest. A nonzero exit stops promotion.
This command never extracts, signs or installs an archive.
