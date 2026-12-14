---
rs/reman-cli: patch
rs/reman-core: patch
rs/reman-worker-manager: patch
---

`reman check --base` accepts the pull request that adopts reman and prepares its first release: when the base has no
release record, the versions of its manifests provide the starting versions, so a prepared version group no longer
conflicts and version-only edits of manifests and lock files no longer need a change file. A branch that did not run
`reman release prepare` still fails, naming the versions it expects.
