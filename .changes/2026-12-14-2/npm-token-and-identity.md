---
rs/reman-cli: minor
rs/reman-core: minor
rs/reman-pm-core: minor
rs/reman-pm-npm: minor
rs/reman-pm-pnpm: minor
rs/reman-protocol-client: minor
rs/reman-protocol-provider: minor
rs/reman-worker: minor
rs/reman-typescript: minor
---

An npm token now takes precedence over the CI's identity, so a package that npm's trusted publishing can't create yet
can be published from CI with a token. With both set, the token uploads the package and the identity adds its
provenance. An empty token or identity variable counts as unset everywhere. Without an identity, npm publishes with
provenance off, so a package's `publishConfig.provenance` no longer stops a publish from a local machine. reman 1.0 with
the new npm worker publishes as it did before.
