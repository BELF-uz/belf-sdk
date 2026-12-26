# Contributing to BELF SDK

Check open pull requests for overlapping work. Start a topic branch from
the target revision and record the base commit in the PR. For changes that
depend on a pending PR, identify the prerequisite and use its branch as
the base until it lands.

Use stable Rust with edition 2024 support, rustfmt and Clippy. The Calendar
walkthrough uses Node.js and npm. Use the .NET 10 SDK for the native C#
example. Run these commands from the repository root.

```sh
git rev-parse HEAD
cargo build --locked -p belf-cli
cargo run --locked -p belf-cli -- doctor
```

## Where to change behaviour

- CLI parsing and end-to-end command tests live in `crates/belf-cli`.
- Manifest and contract checks, generators and packaging live in
  `crates/belf-sdk`. Keep schema files, examples and diagnostics in sync.
- Keep framing and host code independent of the authoring toolchain.
  See [runtime boundaries](docs/native-module-runtime.md).
- Keep business logic in services and dependencies in contracts.
  Preserve module IDs, permission names and Russian/English key parity.

After editing a sample manifest or contract, regenerate its bindings
and review the diff. Never hand-edit a generated binding or its hash.
Only run declared module tests after reviewing their commands.

```sh
cargo run --locked -p belf-cli -- module generate examples/modules/calendar
cargo run --locked -p belf-cli -- module check examples/modules/calendar
git diff -- examples/modules/calendar
```

## Before opening a PR

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
git diff --check
```

- Add a regression test that demonstrates the old behaviour. Include a
  compatibility case for changes to the public format.
- Run the relevant [walkthrough](docs/module-authoring.md) in a fresh
  directory and record any missing toolchains or skipped scenarios.
- Keep commits focused. Explain the observable change, versions, test
  results, compatibility impact and any migration steps in the PR.
- Check the licence of new dependencies and the rights to contributed
  examples. The workspace declares Apache-2.0. Do not include proprietary
  sources, local build output, customer data or secrets.

For sensitive reports, use [SECURITY.md](SECURITY.md).
