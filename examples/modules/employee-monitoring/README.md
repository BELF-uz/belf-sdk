# Employee Monitoring

BELF module ID: `employee-monitoring` (immutable).

This module follows BELF Module Manifest v1 and Module Protocol v1. Business
logic belongs in `services/`; HTTP, event, and job adapters invoke services.
Other modules may consume only generated contracts declared through `dependsOn`.

`employee-monitoring` is the native C# reference. Its manifest declares the
compatible BELF client version and namespaced system-monitoring capabilities.
If that client is absent, only this module is unavailable; base BELF and
browser-capable modules continue to work.

## Commands

```bash
belf module validate .
belf module check .
belf module generate .
belf module test .
belf module package .
```

See [`docs/MODULE.md`](docs/MODULE.md) for the standard module documentation.
