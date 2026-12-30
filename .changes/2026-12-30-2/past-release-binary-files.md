---
rs/reman-core: patch
rs/reman-git: patch
rs/reman-protocol-client: minor
rs/reman-protocol-provider: minor
rs/reman-vcs-core: minor
rs/reman-vcs-git: patch
rs/reman-worker: patch
rs/reman-worker-manager: minor
---

`reman check` reads the binary files of past releases correctly.

It plans past releases from the files of their commits, which it read as text. That damaged binary files such as typeport's protocol histories, so it used the current version groups instead and rejected versions that were already released. `reman-vcs` 2.1 adds the message `ReadFileContents`, which returns bytes: run `reman workers update` to get a `reman-git` that serves it.
