---
rs/reman-cli: patch
rs/reman-core: patch
---

`reman init` no longer proposes a workspace for packages already read by a declared workspace in a parent folder, such
as fixtures below a development workspace. Previously, the resulting overlapping workspaces caused an "is a package of
both" error.
