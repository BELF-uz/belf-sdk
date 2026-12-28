# Packaging and publishing

`belf module package` turns a strictly valid module directory into a
reproducible ZIP artifact. Packaging and publishing are separate: the SDK builds
and hashes, while a controlled service reviews and signs.

## Reproducible archive

For a manifest with `id: calendar` and `version: 1.2.0`:

```bash
belf module package . --output artifacts
```

creates `artifacts/calendar-1.2.0.belf.zip`.

Reproducibility rules are:

- strict `belf module check` succeeds first;
- every file a profile names exists as a regular file: each `entrypoint`,
  every `platforms` executable and a `saas-service` `dockerfile` (a shared,
  extension-neutral native entrypoint resolves to the same path with `.exe`
  on Windows; `platforms` paths are used exactly);
- files are addressed by safe UTF-8 paths relative to the module root;
- portable paths reject backslashes, drive prefixes, control characters,
  traversal components, platform-reserved names, and case-folded collisions;
- entries are sorted lexically;
- compression is `Stored` to avoid compressor-version variation;
- every ZIP timestamp is `1980-01-01 00:00:00`;
- file permissions are fixed to `0644`, except native executables and a
  legacy runtime entrypoint, which are `0755` so extracted Unix modules remain
  executable;
- `.git`, `.superpowers`, `artifacts`, `target`, `node_modules`,
  build-intermediate `obj`, and nested .NET `bin` directories are excluded; a
  root `bin/` remains eligible for a declared native runtime;
- prior `*.belf.zip` files and temporary package files are excluded;
- symlinks and non-regular entries are rejected;
- `module.json` is generated with the module `id` and `version`; BELF Client
  and the native host read it from the installed version directory before
  activation;
- `SHA256SUMS` is generated from all other included files.

The checksum file uses the standard form:

```text
<lowercase-sha256>  belf.module.yaml
<lowercase-sha256>  contracts/module.contract.json
```

It does not list itself. The CLI also prints the SHA-256 of the complete archive.

## Inventory

The archive includes regular module files after exclusions, including:

- `belf.module.yaml`;
- canonical and generated contracts plus `generation.json`;
- services and adapters;
- runtime artifacts that exist under the module root;
- frontend assets;
- module documentation;
- migrations, functions, policies, and database tests;
- declared test sources and runtime project files;
- the generated checksum manifest.

Archive paths named `module.json` and `SHA256SUMS` are reserved so module
content cannot replace the generated identity marker or inventory.

## Output path safety

The default output is module-relative `dist`. A relative output may contain only
portable normal path components and cannot use `..` to escape the module. An
absolute output is allowed for CI artifact directories. Every existing output
ancestor and the final output directory must be a normal directory rather than
a symlink. Temporary archives are created exclusively and the completed bytes
are installed only after they are flushed.

Packaging also relies on strict validation, which rejects symlinks anywhere in
the module. This prevents an archive from reading a host file through a link.
The declared runtime artifact is required; packaging never produces a module
archive that the host cannot start.

## Verification

Before publication:

1. recompute every line in `SHA256SUMS` from extracted bytes;
2. compare the complete archive SHA-256 with release metadata;
3. confirm manifest ID/version and canonical contract ID/version match;
4. confirm generated source and file hashes;
5. run compatibility, dependency, malware, secret, and dependency scans;
6. reproduce the archive from the approved source commit when policy requires.

Extraction code must reject absolute paths, `..`, duplicate paths, symlinks,
oversized entries, excessive total size, and unsupported compression before
writing to disk. Do not extract an untrusted package over an installed module.

## Publishing service

This CLI ends at `belf module package`. It provides no Marketplace upload command. Retain the archive, its digest, the source revision and the SDK revision for review. Obtain the approved submission channel from the operator before sharing a package.

The SDK intentionally accepts no private signing key. A publishing service
should:

1. receive the unsigned package and build evidence;
2. verify module ownership and immutable ID policy;
3. reproduce or independently validate the artifact;
4. run policy and security review;
5. create signed release metadata containing module ID, version, protocol/core
   compatibility, archive hash, publisher, and approval time;
6. store immutable artifacts and an append-only audit record;
7. expose a revocation and rollback channel to hosts.

Hosts trust the publishing root, not a key stored in a developer repository.

## Runtime installation

Install packages into a versioned, immutable directory. Build the registry from
approved versions, verify signatures and hashes, then atomically switch the host
to the new registry. Keep the prior package and registry for operational
rollback.

Run database migrations as a separate controlled step before activating code
that requires them. Because migrations are forward-only, application rollback
must remain compatible with the migrated schema or use a forward repair.

For an installed-client module, release metadata should also identify the
compatible client version and capability set declared in `clientRequirements`.
The browser host continues without that module when no compatible client is
connected.

## Marketplace review

Third-party publication needs additional review of permissions, personal-data
declarations, native privileges, frontend origin and CSP, external endpoints,
dependency provenance, retention, support ownership, and incident response.
Approval is scoped to an exact package hash and version; a new version repeats
the review appropriate to its changes.

See [Security model](security.md) for runtime trust boundaries and
[Testing](testing.md) for the release gate.

## Promotion inputs

Call `package_module_with_metadata(module_root, output, context)` in release CI.
Supply a PackageBuildContext with profile ID, OS, architecture, source repository,
full lowercase source and SDK commits (40 or 64 hex digits), publisher and key
IDs, SBOM digest, workflow identity and fixed creation time in Unix seconds.
The SDK derives module identity, compatibility, size and digest from the
manifest and archive. PackageResult.metadata holds the unsigned bytes.
Sign those bytes unchanged. The flat v1 JSON has sorted ASCII field names,
compact UTF-8 serialization and integer numbers. Keep private keys outside
the module CLI. Verify source, SBOM and workflow provenance separately.

For Marketplace the metadata file has two strings, `publisher` and `belf`.
Each is compact ES256 JWS with typ `belf-package-metadata-v1`. Both payloads
must equal the canonical bytes. Use separate enrolled keys. For Enterprise,
replace `belf` with `organizationPolicy`, a signed organization policy
authorizing the publisher key for at most 900 seconds. Use the matching
channel object with kind `enterprise`, organization, issuer and audience.

The trusted file extends a public JWKS with explicit target pins. The
following shows its shape. Replace the coordinate labels with unpadded
base64url encodings of the respective 32-byte public coordinates.

```json
{
  "keys": [
    {"kid":"studio-1","role":"publisher","kty":"EC","crv":"P-256","alg":"ES256","x":"studio-x","y":"studio-y"},
    {"kid":"review-1","role":"belf","kty":"EC","crv":"P-256","alg":"ES256","x":"review-x","y":"review-y"}
  ],
  "moduleId":"calendar","version":"0.1.0","profile":"api",
  "os":"linux","architecture":"x64","client":"1.5.0","core":"1.2.0",
  "publisherId":"studio","publisherKeyId":"studio-1",
  "channel":{"kind":"marketplace"}
}
```

For Enterprise supply the selected organization's active root with role
`organization` instead of the review key. Never accept the trust file from
the artifact. Pin the approved version to prevent downgrades. The Unix CLI
limits each JSON file to 256 KiB and the archive to 512 MiB. A verified
path can change later. Install from the same verified bytes or revalidate
the exact bytes used by the installer.
