# Reporting a security concern

Keep sensitive details out of public issues, pull requests, CI logs and
sample modules. Start from the [repository security page](https://github.com/BELF-uz/belf-sdk/security).
If GitHub offers **Report a vulnerability**, use that private form.
Otherwise, request a private reporting channel through the contact options
on the [BELF website](https://belf.uz/). Send only a request for contact
until a maintainer confirms a private destination. Never send credentials,
customer files, real telemetry or signing material.

## What to include privately

- SDK commit, CLI version, module version and operating system.
- A short description of the impact and which component is affected.
- The expected and observed behaviour using synthetic data.
- A minimal example and redacted diagnostics if available.

Keep follow-up in the same private channel. Maintainers can use the version
and example to triage the report, coordinate changes with the relevant host
and agree on disclosure. This document makes no response-time commitment.

## Versions and scope

This repository does not publish a supported-version or backport matrix.
Include the exact revision even if the problem occurs on the default branch.
A module's semantic version and protocol version identify different things.

The SDK owns authoring, validation, generated contracts, registry generation
and packaging. The embedding host controls access, execution and isolation.
If a problem spans the two, describe both versions in the same private report.
See the [security model](docs/security.md) for the boundaries.
