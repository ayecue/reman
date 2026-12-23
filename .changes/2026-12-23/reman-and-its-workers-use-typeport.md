---
rs/reman-protocol-client: minor
rs/reman-protocol-provider: minor
rs/reman-schema: minor
rs/reman-worker: minor
rs/reman-worker-manager: minor
rs/reman-core: patch
rs/reman-cli: patch
rs/reman-dotnet: patch
rs/reman-git: patch
rs/reman-github: patch
rs/reman-rust: patch
rs/reman-typescript: patch
rs/reman-worker-test-support: patch
rs/reman-host-core: none
rs/reman-host-github: none
rs/reman-http: none
rs/reman-pm-cargo: none
rs/reman-pm-core: none
rs/reman-pm-dotnet: none
rs/reman-pm-npm: none
rs/reman-pm-pnpm: none
rs/reman-test-support: none
---

reman and its workers use typeport 0.6. The protocols are unchanged, so workers built with reman 1.2 keep working. Crates that use typeport's `duplex` and `typecast` crates together with reman's need 0.6 of them. The generated `attach_dispatch` functions take the dispatch as `&Rc<T>` instead of `Rc<T>`.
