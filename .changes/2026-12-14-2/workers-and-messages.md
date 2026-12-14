---
rs/reman-cli: minor
rs/reman-core: minor
rs/reman-es-core: minor
rs/reman-worker: minor
rs/reman-worker-manager: minor
rs/reman-worker-test-support: minor
---

`reman workers install` replaces an installed worker binary that differs from `reman.lock` and says so, and installing a
development build of a worker removes its other development builds. The new `reman-worker-test-support` crate supports
testing worker programs in other repositories. Messages name the root folder `.`, and `reman show` marks an unset
setting as reman's default.
