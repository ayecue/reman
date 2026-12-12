---
rs/reman-es-core: none
rs/reman-es-rust: none
rs/reman-pm-cargo: none
rs/reman-core: none
rs/reman-worker-protocol: none
rs/reman-test-support: none
---

Crates inheriting `[workspace.package] version` form a version group: a release raises every project of the group to the group's highest level and writes the workspace version once, and rewrites the version requirements of path dependencies on released crates in `[workspace.dependencies]` and in crate manifests, preserving their operators and precision. `Package` has a `version_group`, also in the reman-worker protocol.
