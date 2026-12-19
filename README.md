# BELF SDK

BELF SDK is the language-neutral module development kit for BELF products. Its
Rust CLI scaffolds a fixed module architecture, validates isolation rules,
generates protocol bindings and host registries, runs declared tests, and
creates reproducible packages.

The immutable module ID is the source for every technical name. Module business
logic stays in `services/`; adapters, jobs, routes, and event handlers call that
logic through explicit boundaries. Cross-module integration uses declared
contracts and ID-only events rather than shared tables or implementation imports.

The approved v1 design and implementation plan are available under
[`docs/superpowers`](docs/superpowers). The complete authoring documentation is
added alongside the shipped CLI behavior during the v1 implementation.

## Development

```bash
cargo test --workspace
cargo run -p belf-cli -- --help
```

The `belf` command exposes `module`, `registry`, and `doctor` command families.
