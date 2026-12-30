---
rs/reman-protocol-client: major
rs/reman-protocol-provider: major
rs/reman-schema: major
rs/reman-worker: major
rs/reman-worker-manager: major
rs/reman-worker-test-support: major
rs/reman-pm-core: major
rs/reman-core: major
rs/reman-cli: major
rs/reman-dotnet: major
rs/reman-git: major
rs/reman-github: major
rs/reman-rust: major
rs/reman-typescript: major
rs/reman-host-core: none
rs/reman-host-github: none
rs/reman-http: none
rs/reman-pm-cargo: none
rs/reman-pm-dotnet: none
rs/reman-pm-npm: none
rs/reman-pm-pnpm: none
rs/reman-test-support: none
---

reman and its workers use typeport 1.0, and every worker protocol is now at 2.0.

The binary encoding of typeport 1.0 differs from that of 0.6. Every worker protocol is now at 2.0, so this reman runs only workers built with reman 2.0, and reman 1 doesn't run those: build workers against `reman-worker` 2.0 and run `reman workers update`. Crates that use typeport's `duplex` and `typecast` crates together with reman's need 1.0 of them. `PublishRequest::authentication` of `reman-pm-core` is no longer an `Option`, since every reman that can connect sends it.
