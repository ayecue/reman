---
rs/reman-core: major
rs/reman-cli: major
---

`[version-groups.<name>] projects = [globs]` releases projects from any language at one version. `[[workspace]]`
declares workspaces of several languages in one folder, and `[project] assets` uploads files to an app's release.
reman's release includes binaries for eight targets, its workers, their catalog and `SHA256SUMS`; `cargo binstall
reman-cli` installs the binary.
