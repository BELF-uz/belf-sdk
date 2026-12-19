# Frontend host integration

`belf-saas` should discover frontend modules from the generated registry rather
than from handwritten imports or switches on module IDs. The SDK emits
descriptors; the host supplies loading, capabilities, isolation, routing, and
user experience.

## Host contract

For each module with `frontend`, the registry provides:

- the permanent module ID and version;
- the module runtime plus explicit `compatibility.core` and
  `compatibility.protocol` values;
- optional installed-client requirement, version range, and capabilities;
- the frontend entrypoint;
- sorted route descriptors;
- sorted menu descriptors;
- supported translation locales.

The host must expose a versioned capability object to the module entrypoint. At
minimum it should cover authenticated module API requests, navigation,
localization, telemetry, and access to approved shared UI tokens. Capabilities
are explicit; arbitrary host globals are not part of the contract.

```ts
export interface BelfFrontendCapabilitiesV1 {
  readonly version: 1;
  request(path: string, options?: RequestInit): Promise<unknown>;
  navigate(path: string): void;
  translate(key: string, values?: Record<string, unknown>): string;
  reportError(error: unknown, context: { moduleId: string }): void;
}
```

This interface is a host implementation example. The normative module boundary
is the manifest, registry, and generated `frontend/api.js` behavior.

## Registry-driven loading

Recommended host sequence:

1. load the generated registry at application startup;
2. filter descriptors by core/protocol compatibility;
3. query entitlement state for the active organization;
4. register lazy route and menu descriptors by canonical ID;
5. create a per-module capability object;
6. load the entrypoint inside the appropriate trust boundary;
7. wrap the contribution in independent loading and error states.

Module enablement can change without rebuilding `belf-saas`. The registry says
what can be mounted; organization state says what is enabled. A hidden menu item
does not authorize its backend route.

Base `belf-saas` must not require the installed client. If a descriptor has
`clientRequirements.required: true`, evaluate the authenticated client
handshake before loading that module. A missing capability renders the module's
installation/upgrade state and leaves all other browser routes operational. If
`required` is false, pass capability availability to the module and gate only
the enhanced feature.

## `frontend/api.js`

Module pages issue requests only through their generated API wrapper:

```js
export function createCalendarApi(hostApi) {
  return Object.freeze({
    request(path, options = {}) {
      return hostApi.request(`/api/modules/calendar${path}`, options);
    },
  });
}
```

The host implementation attaches credentials and organization context, applies
timeouts, validates the module path, maps stable error codes, and records
telemetry. Module code must not directly use `fetch`, Axios, Supabase clients,
WebSockets, `XMLHttpRequest`, or native bridge globals.

## Trusted and untrusted modules

Reviewed first-party modules may be bundled or loaded into the main application
realm through the registry. Give each one a React error boundary and lazy-load
boundary so a module failure cannot blank the entire application.

Untrusted or third-party UI must use a separate origin in a sandboxed iframe.
The iframe receives the same logical capability contract through a validated
message bridge. The host validates origin, module ID, message schema, request
path, size, and correlation ID. It never passes session tokens or the native
bridge object into the iframe.

## Native client capability negotiation

`belf-saas` can run in browsers and inside desktop/mobile shells with different
native features. A frontend module declares platform-independent needs to the
host; it does not inspect `window.external`, `chrome.webview`, WebKit message
handlers, or equivalent globals.

The host maps a versioned capability to the available client. If an installed
client is too old, render a module-scoped unavailable state with an upgrade
action. Do not partially mount a module that requires a missing privileged
capability.

Capability IDs are derived from the module ID, such as
`employee-monitoring.screen-capture`. The client handshake reports available
IDs and its semantic version; the host compares both with registry metadata.

## Routes, menus, and legacy aliases

Canonical registry routes use the immutable module ID. Existing public URLs can
remain host-owned aliases during migration: `/communication` may redirect to a
canonical `messaging` route, and `/control` may redirect to the chosen canonical
monitoring ID. Aliases never become alternate module IDs.

Before mounting, the host detects duplicate route and menu IDs across the
combined registry and its built-in routes. A collision fails deployment or
disables the conflicting contribution with an actionable error; mounting order
must not choose a winner silently.

## Localization and styles

Every frontend module includes `ru` and `en`; their JSON leaf keys stay in
parity. Registry locale declarations allow the host to preload the appropriate
bundle. Translation keys start with `modules.<id>.`.

Module CSS classes start with `belf-module-<id>-`. Modules consume shared design
tokens and approved components from a public frontend SDK. They do not override
global element selectors or reach into another module's DOM.

## Error and loading isolation

Maintain separate states per module:

- registry or compatibility failure;
- organization-disabled state;
- entrypoint loading state;
- capability-unavailable state;
- runtime render failure;
- backend error returned by `api.js`.

Log canonical module ID, version, route ID, organization correlation ID, and
host build. Do not include request payloads or personal data by default.

## Security and authorization

Frontend checks improve experience but do not protect data. The host backend
repeats organization, module-enabled, permission, and contract checks for every
request. CSP, iframe sandbox flags, origin allowlists, Subresource Integrity or
signed release metadata, and dependency scanning belong to the host deployment
policy.

See [Security model](security.md) and [Backend host integration](backend-host.md)
for the server-side half of the contract.

## Host verification

`belf-saas` integration tests should cover:

- deterministic registry loading;
- one module failing without affecting another;
- disabled and incompatible module states;
- missing native capability behavior;
- route and menu collision handling;
- `ru`/`en` locale loading and fallback;
- request path scoping through `frontend/api.js`;
- isolation of an untrusted iframe bridge.
