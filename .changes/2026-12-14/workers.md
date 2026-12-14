---
rs/reman-cli: major
rs/reman-core: major
rs/reman-es-core: major
rs/reman-es-dotnet: major
rs/reman-es-rust: major
rs/reman-es-typescript: major
rs/reman-host-core: major
rs/reman-host-github: major
rs/reman-http: major
rs/reman-pm-cargo: major
rs/reman-pm-core: major
rs/reman-pm-dotnet: major
rs/reman-pm-npm: major
rs/reman-pm-pnpm: major
rs/reman-protocol-client: major
rs/reman-protocol-provider: major
rs/reman-schema: major
rs/reman-test-support: major
rs/reman-vcs-core: major
rs/reman-vcs-git: major
rs/reman-worker: major
rs/reman-worker-manager: major
rs/reman-rust: major
rs/reman-typescript: major
rs/reman-dotnet: major
rs/reman-git: major
rs/reman-github: major
---

Ecosystems, package managers, registries, version control and hosts now run in workers. This adds the `reman-worker`,
`reman-ecosystem`, `reman-package-manager`, `reman-registry`, `reman-vcs` and `reman-host` protocols, the shared
`reman` schema, and the official `reman-rust`, `reman-typescript`, `reman-dotnet`, `reman-git` and `reman-github`
workers. It also adds worker catalogs, `reman.lock` format 2, the `reman workers update`, `install`, `list` and
`catalog` commands, and `[repository] vcs` and `host`. The public bindings are `reman-schema`, `reman-protocol-client`
and `reman-protocol-provider`. Calls have timeouts and stream batch results; request retries report their waits.
`[plugins]`, `reman plugins` and `reman-plugin.json` were removed; there is no migration from 0.x.
