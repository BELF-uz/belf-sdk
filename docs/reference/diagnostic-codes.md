# Diagnostic codes

Diagnostics are stable machine-readable identifiers returned by `belf module
validate` and `belf module check`. Human messages can become clearer without
changing automation. Treat any diagnostic with severity `error` as a failed
gate.

## Stable codes

### Filesystem and structure

| Code | Meaning |
| --- | --- |
| `BELF-FS-ROOT` | Module root is missing, unreadable, a symlink, or not a normal directory. |
| `BELF-FS-READ` | A directory or entry cannot be inspected. |
| `BELF-FS-SYMLINK` | A symlink exists inside the module. |
| `BELF-STRUCTURE-MISSING` | A required canonical directory is absent. |

### Manifest

| Code | Meaning |
| --- | --- |
| `BELF-EXECUTION-PROFILE` | Check exclusive runtime declarations, distinct profile IDs, paths and kind-specific fields. |
| `BELF-MANIFEST-LOAD` | `belf.module.yaml` cannot be read or parsed. |
| `BELF-MANIFEST-SCHEMA` | Raw manifest data does not conform to the bundled JSON Schema. |
| `BELF-MANIFEST-SCHEMA-VERSION` | `schemaVersion` is not `1`. |
| `BELF-MANIFEST-DISPLAY-NAME` | English or Russian display name is empty. |
| `BELF-MANIFEST-VERSION` | Module version is not semantic. |
| `BELF-MANIFEST-COMPATIBILITY` | Core range is invalid or protocol is not v1. |
| `BELF-MANIFEST-RUNTIME` | Runtime kind, language, or entrypoint is invalid. |
| `BELF-MANIFEST-CLIENT-REQUIREMENTS` | Installed-client version/capabilities are invalid, empty, duplicate, or outside the module namespace. |
| `BELF-MANIFEST-DEPENDENCY-SELF` | Module depends on itself. |
| `BELF-MANIFEST-DEPENDENCY-DUPLICATE` | Dependency ID appears more than once. |
| `BELF-MANIFEST-DEPENDENCY-VERSION` | Dependency version range is invalid. |
| `BELF-MANIFEST-DEPENDENCY-UNDECLARED` | Subscription or use names an undeclared module. |
| `BELF-MANIFEST-PERMISSION-NAMESPACE` | Permission is outside the module namespace. |
| `BELF-MANIFEST-DUPLICATE-PERMISSION` | Permission ID is duplicated. |
| `BELF-MANIFEST-DUPLICATE-ROUTE` | Route ID or method/path collides. |
| `BELF-MANIFEST-ROUTE-PERMISSION` | Route references an undeclared permission. |
| `BELF-MANIFEST-ROUTE` | Route path or handler is unsafe. |
| `BELF-MANIFEST-RPC` | RPC ID/function is duplicate or not module-owned. |
| `BELF-MANIFEST-RPC-PERMISSION` | RPC references an undeclared permission. |
| `BELF-MANIFEST-DUPLICATE-EVENT` | Published/subscribed event ID is duplicated. |
| `BELF-MANIFEST-EVENT` | Published event namespace or delivery mode is invalid. |
| `BELF-MANIFEST-JOB` | Job ID/handler is duplicate or unsafe. |
| `BELF-MANIFEST-MIGRATIONS` | Migration mode is not `forward-only`. |
| `BELF-MANIFEST-DATA-OWNERSHIP` | Table is outside the module SQL namespace. |
| `BELF-MANIFEST-STORAGE-OWNERSHIP` | Storage path is outside `modules/<id>/`. |
| `BELF-MANIFEST-PATH` | Runtime, handler, hook, or frontend path is unsafe or escapes the module. |
| `BELF-MANIFEST-FRONTEND` | Frontend entrypoint/locales are invalid. |

### Canonical contract

| Code | Meaning |
| --- | --- |
| `BELF-CONTRACT-LOAD` | Canonical contract cannot be read or parsed. |
| `BELF-CONTRACT-SCHEMA` | Raw contract data does not conform to the bundled JSON Schema. |
| `BELF-CONTRACT-MANIFEST-MISMATCH` | Contract ID/version differs from the manifest. |
| `BELF-CONTRACT-SCHEMA-VERSION` | Contract schema version is not `1`. |
| `BELF-CONTRACT-VERSION` | Contract version is not semantic. |
| `BELF-CONTRACT-TYPE-NAME` | Named type is not ASCII PascalCase. |
| `BELF-CONTRACT-FIELD-NAME` | A field name is not portable lower camel case. |
| `BELF-CONTRACT-ID` | A command or event ID does not exactly match the module namespace and kebab-case rule. |
| `BELF-CONTRACT-IDENTIFIER-COLLISION` | Distinct source names collapse to the same generated language identifier. |
| `BELF-CONTRACT-TYPE-UNSUPPORTED` | Field or array item uses an unsupported type. |
| `BELF-CONTRACT-TYPE-OPTIONS` | `items`/`reference` appears on an incompatible type. |
| `BELF-CONTRACT-REFERENCE` | Named input, output, payload, or reference type is missing. |
| `BELF-CONTRACT-COMMAND` | Command is duplicate or outside the module namespace. |
| `BELF-CONTRACT-EVENT` | Event is duplicate or outside the module namespace. |
| `BELF-CONTRACT-EVENT-IDEMPOTENCY` | Contract event does not require idempotency. |
| `BELF-CONTRACT-EVENT-ID-ONLY` | Event payload includes a non-ID, optional, or invalid field. |

### Module Protocol

| Code | Meaning |
| --- | --- |
| `BELF-PROTOCOL-VERSION-UNSUPPORTED` | Envelope protocol version is not `1`. |
| `BELF-PROTOCOL-MESSAGE-ID` | Message ID is not a safe opaque ID. |
| `BELF-PROTOCOL-MODULE-ID` | Envelope module ID is not canonical. |
| `BELF-PROTOCOL-ORGANIZATION-ID` | Required organization ID is absent or unsafe. |
| `BELF-PROTOCOL-DEVICE-ID` | Optional trusted device ID is unsafe. |
| `BELF-PROTOCOL-TIMESTAMP` | Timestamp is not RFC 3339. |
| `BELF-PROTOCOL-IDEMPOTENCY` | Required idempotency key is absent or unsafe. |
| `BELF-PROTOCOL-NAME` | Message name is outside the module namespace. |
| `BELF-PROTOCOL-EVENT-ID-ONLY` | Runtime event payload is not ID-only. |
| `BELF-PROTOCOL-CONTRACT` | Message name or payload does not match its canonical command/result/event contract. |

### Imports, SQL, and authorization

| Code | Meaning |
| --- | --- |
| `BELF-IMPORT-NON-CONTRACT` | Code imports another module outside its contract entrypoint. |
| `BELF-IMPORT-UNDECLARED-DEPENDENCY` | Imported module is absent from `dependsOn`. |
| `BELF-SQL-CROSS-MODULE-JOIN` | SQL joins a non-core table outside module ownership. |
| `BELF-SQL-CROSS-MODULE-FOREIGN-KEY` | Foreign key targets a non-core foreign module table. |
| `BELF-SQL-DEPRECATED-AUTH-ROLE` | SQL uses forbidden `auth.role()`. |
| `BELF-SQL-FUNCTION-SECURITY` | Module function is not explicitly `SECURITY INVOKER`. |
| `BELF-SQL-FUNCTION-GRANTS` | Function does not revoke default public execution. |
| `BELF-SQL-RLS-MISSING` | Declared table lacks RLS enablement in a migration. |
| `BELF-SQL-POLICY-MISSING` | Declared table lacks its policy file. |
| `BELF-MIGRATION-FORWARD-ONLY` | Migration contains destructive SQL. |
| `BELF-MIGRATION-NAMESPACE` | Migration filename lacks sequence/module ownership. |
| `BELF-AUTHORIZATION-ORDER` | Route authorization order is not organization → module → permission → contract. |

### Events and personal data

| Code | Meaning |
| --- | --- |
| `BELF-EVENT-AFTER-COMMIT` | Published event is not marked after-commit. |
| `BELF-EVENT-CONTRACT-MISSING` | Published event is absent from the canonical contract. |
| `BELF-EVENT-HANDLER-MISSING` | Declared handler entrypoint cannot be found. |
| `BELF-EVENT-HANDLER-IDEMPOTENCY` | Subscription/implementation lacks idempotency. |
| `BELF-PII-HOOKS` | Personal data lacks export or deletion hooks. |
| `BELF-PII-HOOK-MISSING` | Declared personal-data hook file is missing. |
| `BELF-PII-DISABLE-DELETES-DATA` | Disable hook appears to delete module data. |

### Frontend

| Code | Meaning |
| --- | --- |
| `BELF-FRONTEND-API-MISSING` | Frontend module lacks `frontend/api.js`. |
| `BELF-FRONTEND-DIRECT-NETWORK` | Frontend bypasses the host API capability. |
| `BELF-FRONTEND-TRANSLATION-PARITY` | `ru`/`en` files are invalid or have different keys. |
| `BELF-FRONTEND-CSS-NAMESPACE` | CSS class is outside the module prefix. |

### Documentation, tests, and generation

| Code | Meaning |
| --- | --- |
| `BELF-DOCS-SECTIONS` | `docs/MODULE.md` lacks a uniform required section. |
| `BELF-TEST-LAYER-MISSING` | An active module layer has no test file. |
| `BELF-TEST-DENIAL-COVERAGE` | Table/RPC test omits a mandatory denial case. |
| `BELF-GENERATED-MISSING` | Generated metadata or a listed binding is absent. |
| `BELF-GENERATED-HASH` | Generated source hash or file content is stale/modified. |

## JSON shape

Machine-readable output contains diagnostics with `code`, `severity`, `path`,
and `message`:

```json
{
  "diagnostics": [
    {
      "code": "BELF-GENERATED-MISSING",
      "severity": "error",
      "path": "contracts/generated/generation.json",
      "message": "generated language bindings are missing; run `belf module generate`"
    }
  ]
}
```

Automation should match `code` and use `path` for editor location. Messages are
for people and can improve within the same SDK major version.
