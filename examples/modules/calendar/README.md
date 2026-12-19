# Calendar

BELF module ID: `calendar` (immutable).

This module follows BELF Module Manifest v1 and Module Protocol v1. Business
logic belongs in `services/`; HTTP, event, and job adapters invoke services.
Other modules may consume only generated contracts declared through `dependsOn`.

`calendar` is the browser-first full-stack reference: it contributes routes,
menu metadata, translations, services, events, jobs, SQL, and frontend code
without requiring the BELF desktop client.

## Commands

```bash
belf module validate .
belf module check .
belf module generate .
belf module test .
belf module package .
```

See [`docs/MODULE.md`](docs/MODULE.md) for the standard module documentation.
