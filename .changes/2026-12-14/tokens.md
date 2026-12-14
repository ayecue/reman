---
rs/reman-cli: major
rs/reman-core: major
rs/reman-http: major
rs/reman-host-github: major
rs/reman-pm-cargo: major
rs/reman-worker: major
rs/reman-worker-manager: major
---

Tokens never reach workers. reman sends authenticated registry and host requests only to declared origins, rejects a
worker's own `Authorization` header, and removes token variables from worker environments. Requests are retried after
rate limits and server errors; `GET` and `HEAD` are also retried after connection resets and timeouts.
