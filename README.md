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

```bash
cargo run -p belf-cli -- module new calendar
cd calendar
../target/debug/belf module add route list-events
../target/debug/belf module generate
../target/debug/belf module validate
```

Use `belf module check`, `belf module test`, and `belf module package` as the
release gate. Hosts consume only generated registries and extension interfaces;
the SDK does not require the BELF core to be rewritten in Rust.
