# Module Protocol v1

Module Protocol v1 is the language-neutral runtime boundary for BELF modules.
Its canonical JSON schemas are
[`protocol/module-protocol-v1.schema.json`](../protocol/module-protocol-v1.schema.json)
and
[`protocol/module-contract-v1.schema.json`](../protocol/module-contract-v1.schema.json).

The protocol is transport-independent. A host can carry one JSON envelope per
stdio frame, Windows named-pipe frame, Unix-domain-socket frame, or authenticated
remote request without changing command and event semantics.

The shipped Rust runtime uses newline-delimited JSON over stdio. Each UTF-8 JSON
object ends with `\n`; stdout is protocol-only and stderr is diagnostic-only.
The reader rejects incomplete EOF, invalid UTF-8/JSON, and frames beyond its
configured byte limit before unbounded allocation. See
[Native module runtime](native-module-runtime.md).

A [profile](execution-profiles.md) selects transport and deployment. The envelope identifies the module across transports.

## Envelope

```json
{
  "protocolVersion": 1,
  "messageId": "msg-01JABC",
  "moduleId": "calendar",
  "organizationId": "org-42",
  "deviceId": "device-17",
  "kind": "command",
  "name": "calendar.list-events",
  "timestamp": "2026-12-19T09:30:00+05:00",
  "idempotencyKey": "calendar:list:org-42:request-7",
  "payload": {
    "organizationId": "org-42"
  }
}
```

| Field | Rule |
| --- | --- |
| `protocolVersion` | Exactly `1`. |
| `messageId` | Safe opaque ID, 1–160 characters. |
| `moduleId` | Canonical immutable module ID. |
| `organizationId` | Required for command, result, and event messages. |
| `deviceId` | Optional trusted device context; native clients set it from host authorization, never from web content. |

`organizationId`, `deviceId`, and `idempotencyKey` are optional members. When
a message has no value for one of them, the member is omitted; `null` is not a
valid value and readers reject it.
| `kind` | `command`, `result`, `event`, `error`, or `health`. |
| `name` | Starts with `<moduleId>.`, except health messages. |
| `timestamp` | RFC 3339 timestamp with an offset. |
| `idempotencyKey` | Required for commands and events; safe opaque ID. |
| `payload` | Validated against the named contract type. |

Opaque IDs start with an ASCII letter or digit and then contain only letters,
digits, `_`, `-`, `.`, or `:`. They are identifiers, not display text.

## Message kinds

- A `command` requests one declared operation and requires organization and
  idempotency context. Native client hosts also attach their authenticated
  `deviceId`.
- A `result` correlates with a command through host state and returns a declared
  output type. It reuses the command `messageId` and `name`.
- An `event` announces a committed state change. Its payload contains IDs only.
- An `error` answers a command with a stable module-namespaced error name, such
  as `calendar.event-not-found`, and structured data. It reuses the command
  `messageId`, not its `name`.
- A `health` message supports process readiness and liveness without an
  organization. Its payload `status` is `ready` or `ok` while the module can
  take commands; any other value, such as `degraded` or `failing`, reports
  that it cannot.

Transport implementations must authenticate the peer, apply size and timeout
limits, correlate results to commands, and reject unsolicited messages. Those
transport mechanics are host responsibilities rather than fields added to the
v1 contract.

The native host accepts exactly one terminal `result` or `error` for a pending
command. The response repeats the command `messageId`, `organizationId`, and
`deviceId`; a `result` also repeats its `name`. Duplicate, orphan, mismatched
ID, mismatched result name, mismatched organization or device, and
mismatched-module responses make the session unhealthy. Events remain
independent and may arrive while a command is pending; each belongs to the
session organization and either omits `deviceId` or names the session device.

Envelope validation and contract validation are separate, mandatory steps.
`ProtocolEnvelope::validate()` checks only the common envelope invariants.
`ProtocolEnvelope::validate_against(contract)` additionally verifies that the
named command, result, or event exists in `contracts/module.contract.json` and
that its payload has exactly the required fields and compatible value shapes.
A host must call the contract-aware form before dispatching domain work.

An installed client can report its version and capability IDs in an
authenticated health handshake payload. The host compares that data with the
module's manifest `clientRequirements`; capability negotiation does not change
domain command/event payloads.

## Canonical contract

`contracts/module.contract.json` contains:

- `schemaVersion`, `moduleId`, and module `version`;
- named PascalCase `types`;
- namespaced `commands` with input and output type names;
- namespaced `events` with payload type names and required idempotency.

Example:

```json
{
  "schemaVersion": 1,
  "moduleId": "calendar",
  "version": "1.2.0",
  "types": {
    "CalendarListEventsInput": {
      "fields": {
        "organizationId": { "type": "id", "required": true }
      }
    },
    "CalendarListEventsResult": {
      "fields": {
        "eventIds": { "type": "array", "items": "id", "required": true }
      }
    },
    "EventCreatedPayload": {
      "fields": {
        "eventId": { "type": "id", "required": true }
      }
    }
  },
  "commands": [
    {
      "id": "calendar.list-events",
      "input": "CalendarListEventsInput",
      "output": "CalendarListEventsResult"
    }
  ],
  "events": [
    {
      "id": "calendar.event-created",
      "payload": "EventCreatedPayload",
      "idempotency": "required"
    }
  ]
}
```

## Type system

The deliberately small type set maps consistently across languages:

| Contract type | Meaning |
| --- | --- |
| `id` | Opaque identifier string. |
| `string` | UTF-8 text. |
| `boolean` | Boolean. |
| `integer` | Integer number. |
| `number` | General number. |
| `timestamp` | RFC 3339 timestamp string. |
| `bytes` | Transport-encoded bytes represented by generated language types. |
| `json` | Unconstrained JSON value. |
| `reference` | Reference to another named contract type. |
| `array` | Array of a primitive or named type. |

`reference` requires `reference`; `array` requires `items`; other types accept
neither option. Optional fields set `required: false`.

## Event payload rule

Event fields are required IDs or ID arrays. A scalar field name ends in `Id` and
uses type `id`; an array field name ends in `Ids` and uses `array` of `id`.
Names, email addresses, screenshots, timestamps, or copied entity bodies do not
belong in an event. The consumer loads current data through an authorized
contract when needed.

This keeps events small, avoids stale duplicated personal data, and makes
redaction and access decisions occur at read time.

## Idempotency and delivery

Commands and events carry an idempotency key. The host or module persists the
key with the outcome before acknowledging work. A retry with the same key
returns or observes the prior outcome rather than applying the change twice.

Publishers write an outbox record in the same database transaction as their
state change. Delivery begins after commit. A rolled-back transaction therefore
cannot leak an event. Consumers claim the idempotency key before side effects.

## Generated bindings

`belf module generate` emits:

- `contracts/generated/contracts.ts`;
- `contracts/generated/Contracts.cs`;
- `contracts/generated/contracts.rs`;
- `contracts/generated/contracts.go`;
- `contracts/generated/generation.json`.

Every source file has a generated header and the canonical source SHA-256.
`generation.json` records each output hash. Manual edits fail strict checking;
change the canonical JSON and regenerate instead.

Dependencies produce imports only for contracts listed in `dependsOn`. The
generated bindings do not expose services, tables, adapters, or frontend code.

## Compatibility

The manifest and contract module ID and version must match. Module Protocol v1
does not negotiate a different interpretation of the same fields. A host checks
`compatibility.protocol` and the core semantic-version range before starting a
module. A future breaking envelope requires a new protocol version and an
explicit host adapter.

For host implementation details, see
[Native module runtime](native-module-runtime.md),
[Backend host integration](backend-host.md), and [Security model](security.md).

## Signed authorization inputs

The [four signed contracts](entitlement-leases.md#contracts-and-verification-order)
use compact JWS. Preserve the received signing input exactly. Authenticate
the grant before processing a paid command. An ordinary protocol envelope
cannot replace a device proof.
