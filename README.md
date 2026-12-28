# BELF SDK

BELF SDK is the language-neutral module development kit for BELF products. Its
Rust CLI scaffolds a fixed module architecture, validates isolation rules,
generates protocol bindings and host registries, runs declared tests, and
creates reproducible packages.

The immutable module ID is the source for every technical name. Module business
logic stays in `services/`; adapters, jobs, routes, and event handlers call that
logic through explicit boundaries. Cross-module integration uses declared
contracts and ID-only events rather than shared tables or implementation imports.

Start with the [complete SDK documentation](docs/README.md). The approved v1
design and implementation plan remain available under
[`docs/superpowers`](docs/superpowers) as engineering history.

## Development

```bash
cargo test --workspace
cargo run -p belf-cli -- --help
```

The `belf` command exposes `module`, `registry`, and `doctor` command families.

## Quick start

Use stable Rust (edition 2024), Node.js 22 or 24 and npm. From the repository
root in a POSIX shell, install this checkout into a temporary directory.

```sh
demo=$(mktemp -d)
cargo install --locked --path crates/belf-cli --root "$demo/tools"
export PATH="$demo/tools/bin:$PATH"
cd "$demo"
```

Create and test a backend module in the empty workspace.

```sh
belf module new calendar --preset backend
cd calendar
belf module generate
belf module validate
belf module check
belf module test
belf module package
```

The generated smoke test checks the runtime health response. The output
`dist/calendar-0.1.0.belf.zip` includes a checksum inventory. This exercise
makes no upload. The [authoring guide](docs/module-authoring.md) explains
how to add a route, tests and a dependency. See the [CLI reference](docs/cli.md)
for options, [contribution guide](CONTRIBUTING.md) for checks and
[security policy](SECURITY.md) for private reporting.

For signed commercial modules start with the [conformance handoff](docs/entitlement-leases.md#conformance-handoff)
and [promotion inputs](docs/packaging-and-publishing.md#promotion-inputs).
