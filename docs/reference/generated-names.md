# Generated names

Every durable technical namespace derives from the immutable module ID. Display
names, product labels, and legacy URLs do not participate in generation.

## Calendar example

For `id: calendar`:

| Namespace | Generated value |
| --- | --- |
| Directory/registry key | `calendar` |
| SQL prefix | `calendar_` |
| Module API base | `/api/modules/calendar` |
| Permission prefix | `calendar.` |
| Event/command prefix | `calendar.` |
| Error prefix | `CALENDAR_` |
| Storage prefix | `modules/calendar/` |
| CSS prefix | `belf-module-calendar-` |
| Translation prefix | `modules.calendar.` |
| Client capability prefix | `calendar.` |

Examples:

```text
calendar.list-events
calendar.event-created
calendar_events
calendar_get_events
0001_calendar_create_events.sql
modules/calendar/exports/report.csv
belf-module-calendar-page-overview
modules.calendar.pages.overview
CALENDAR_ACCESS_DENIED
calendar.native-notifications
```

## Hyphenated ID example

For `id: employee-monitoring`, preserve the hyphen where the target namespace
supports it and convert it to `_` only where required:

| Namespace | Generated value |
| --- | --- |
| Directory/registry key | `employee-monitoring` |
| SQL prefix | `employee_monitoring_` |
| Module API base | `/api/modules/employee-monitoring` |
| Permission/event prefix | `employee-monitoring.` |
| Error prefix | `EMPLOYEE_MONITORING_` |
| Storage prefix | `modules/employee-monitoring/` |
| CSS prefix | `belf-module-employee-monitoring-` |
| Translation prefix | `modules.employee-monitoring.` |
| C# namespace segment | `EmployeeMonitoring` |
| Rust crate segment | `employee_monitoring` |
| Go package stem | `employeemonitoringcontracts` |

Installed-client capabilities use the permanent ID, for example
`employee-monitoring.system-events` and
`employee-monitoring.screen-capture`.

## Resource derivation

For `belf module add route list-events` in `calendar`:

- logical command/permission: `calendar.list-events`;
- manifest path: `/list-events`;
- service: `services/calendar-list-events-service.ts`;
- adapter: `adapters/http/calendar-list-events-route.ts`;
- contract types: `CalendarListEventsInput` and `CalendarListEventsResult`;
- host endpoint: API base plus manifest path.

For `belf module add event event-created`:

- event: `calendar.event-created`;
- payload type: `EventCreatedPayload`;
- publisher: `services/calendar-event-created-publisher.ts`.

For `belf module add handler messaging.message-created`:

- subscription ID remains `messaging.message-created`;
- consuming files are owned by calendar and start with `calendar-`;
- `messaging` must be present in `dependsOn`.

For `belf module add migration create-events`:

- table: `calendar_events`;
- migration: `db/migrations/0001_calendar_create_events.sql`;
- policy: `db/policies/calendar_events.sql`;
- denial test: `db/tests/calendar_events_policy.sql`.

For `belf module add rpc get-events`:

- RPC ID and permission: `calendar.get-events`;
- SQL function: `calendar_get_events`;
- function file: `db/functions/calendar_get_events.sql`;
- denial test: `db/tests/calendar_get_events_denial.sql`.

For `belf module add page overview`:

- route/menu ID: `calendar.overview`;
- route: `/calendar/overview`;
- component: `CalendarOverviewPage`;
- CSS class prefix remains `belf-module-calendar-`;
- translation leaf `pages.overview` is added to both locale files and is
  addressed by the host under `modules.calendar.`.

## File and language transformations

The canonical ID never changes. Generators apply deterministic transformations
only at syntax boundaries:

- kebab-case for directories, URLs, module IDs, and most file stems;
- snake_case for SQL, Rust and Python identifiers, and Python file stems such
  as `calendar_list_events_route.py`;
- PascalCase for C# namespaces, generated contract type names, and Java and
  Kotlin file stems such as `CalendarListEventsRoute.java`;
- SCREAMING_SNAKE_CASE for error or Rust constant names;
- concatenated lowercase for Go package names and the Java and Kotlin package
  `uz.belf.modules.<id>` where hyphens are invalid.

The manifest records each adapter at the path its language gives it, so a
Python route is `adapters/http/calendar_list_events_route`.

Do not choose a second alias for any of these forms. Use the generated mapping.

## Stability rule

Renaming a display name is safe. Renaming a module ID is a new module and
requires an explicit data/contract migration. Existing tables, permissions,
events, stored enablement records, packages, and client capabilities retain the
original ID.
