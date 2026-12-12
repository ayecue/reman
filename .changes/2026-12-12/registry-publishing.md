---
rs/reman-cli: none
rs/reman-core: none
rs/reman-host-core: none
rs/reman-host-github: none
rs/reman-pm-cargo: none
rs/reman-pm-core: none
rs/reman-test-support: none
rs/reman-vcs-core: none
rs/reman-vcs-git: none
rs/reman-worker-client: none
---

`release publish` uploads the released packages of a language with `publish = true` that its registry lacks (crates.io
for Cargo) before tagging, and `--env-file` reads its tokens from a file git doesn't track.
