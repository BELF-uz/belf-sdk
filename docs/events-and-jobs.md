# Events and jobs

Events connect modules asynchronously without importing implementations or
joining foreign tables. Jobs let a host schedule module work while preserving
organization, enablement, permission, retry, and observability boundaries.

## Event delivery

An event describes a committed state change. The publisher records it in an
outbox inside the same transaction as domain data. A dispatcher makes the event
visible only after commit.

```text
begin transaction
  write module-owned state
  write outbox(event ID, name, ID-only payload, idempotency key)
commit
dispatch committed outbox record
```

If the transaction rolls back, there is no visible event. Delivery is at least
once: a dispatcher can retry, so consumers must be idempotent.

## Event declaration

The manifest and canonical contract both declare a published event:

```yaml
events:
  publishes:
    - id: calendar.event-created
      contract: EventCreatedPayload
      delivery: after-commit
```

```json
{
  "id": "calendar.event-created",
  "payload": "EventCreatedPayload",
  "idempotency": "required"
}
```

The publisher owns the event ID forever. A renamed display label does not rename
the event.

## Payload design

Payload fields are required IDs or ID arrays:

```json
{
  "eventId": "evt-42",
  "participantIds": ["employee-1", "employee-2"]
}
```

Do not include titles, email addresses, screenshots, status copies, or nested
entities. A consumer uses the ID with an authorized contract call if it needs
current content. This limits stale copies and personal-data propagation.

## Subscription and idempotency

A subscription names an event from the current module or a declared dependency:

```yaml
events:
  subscribes:
    - id: messaging.message-created
      handler: adapters/events/calendar-messaging-message-created-handler
      idempotent: true
```

The handler first claims the protocol idempotency key in durable storage. If the
claim already exists, it acknowledges the duplicate without repeating side
effects. Persist the claim and local state atomically when possible. For an
external side effect, pass a stable idempotency key to the provider or maintain
an explicit state machine.

Retries use bounded exponential backoff. After the configured attempt or age
limit, move the envelope and a redacted error to a dead-letter workflow. An
operator can inspect and replay it without changing the event ID or key.

## Ordering and concurrency

Protocol v1 does not promise global ordering. If a domain needs order, use an
aggregate ID and a publisher sequence in module-owned state, then serialize or
reject stale transitions in the consumer. Do not rely on arrival time across
organizations or aggregates.

Limit concurrent handlers per module and organization to protect shared
resources. A slow consumer must not block unrelated modules.

## Event evolution

Adding a new optional interpretation is safe only when old consumers can ignore
it; v1 event fields themselves remain required IDs. A breaking meaning or shape
gets a new event name. Keep the old publisher during a measured compatibility
window and remove it only after every declared consumer has migrated.

Registry dependency validation catches unavailable modules and incompatible
module versions, but deployment orchestration still orders publisher and
consumer releases safely.

## Jobs

Jobs are declared in the manifest:

```yaml
jobs:
  - id: calendar.daily-reminder
    schedule: "0 9 * * *"
    handler: adapters/jobs/calendar-daily-reminder-job
```

The host owns schedule parsing and time-zone policy. Before each invocation it
resolves an organization, verifies that the module is enabled, creates a stable
run/idempotency key, and applies concurrency and retry limits. The adapter then
calls a framework-independent service.

Decide explicitly whether a schedule is UTC, organization-local, or user-local.
Record the resolved scheduled instant so a daylight-saving transition or retry
does not create a second logical run.

## Disable and deployment behavior

Disabling a module stops new event delivery and job dispatch for that
organization. In-flight work reaches a safe cancellation or completion point.
Queued data remains for controlled resume or retention; disabling never deletes
module state.

During upgrade, stop dispatch, drain or checkpoint handlers, start the compatible
runtime, require health readiness, then resume. Preserve idempotency storage
across versions.

## Observability

Record module ID/version, event or job ID, organization ID in protected
telemetry, message/run ID, idempotency key hash, attempt, duration, and outcome.
Avoid payload logging. Alerts should distinguish publisher backlog, handler
failures, dead-letter growth, scheduler delay, and runtime unavailability.

## Verification

Tests cover contract shape, after-commit publication, rollback suppression,
duplicate delivery, retry after partial failure, disabled-module behavior,
foreign-organization rejection, missing permissions, dead-letter replay, and
job concurrency. See [Testing](testing.md) and
[Module Protocol v1](module-protocol-v1.md).
