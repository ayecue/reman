---
rs/reman-cli: minor
rs/reman-core: minor
rs/reman-es-rust: minor
rs/reman-es-dotnet: minor
rs/reman-pm-cargo: minor
rs/reman-pm-npm: minor
rs/reman-pm-pnpm: minor
rs/reman-pm-dotnet: minor
rs/reman-rust: minor
rs/reman-typescript: minor
rs/reman-dotnet: minor
---

`reman init` finds a repository whose single package is at its root: a crate without a Cargo workspace, an npm or pnpm
package without workspaces, or a lone .NET project. The root `reman.toml` may now declare that package's `[project]`.
Running `init` again adds only missing settings, such as workspaces or `[repository]`, to an existing `reman.toml`.
Without `reman.lock`, `init` first locks and installs the workers.
