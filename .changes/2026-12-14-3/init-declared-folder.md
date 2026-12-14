---
rs/reman-cli: patch
rs/reman-core: patch
---

`reman init` no longer adds a workspace that would read the packages of another workspace in the same folder, which made
the next command fail; it lists the workspaces it omits for review. Workspaces of different packages in one folder are
still added. The error for a package that two workspaces read names both workspaces' languages, and messages about a
workspace's package manager name the root folder `.`.
