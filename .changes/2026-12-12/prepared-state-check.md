---
rs/reman-core: minor
rs/reman-cli: minor
---

In pull-request versioning, `reman check` without `--base` requires the prepared state of the main branch: it fails on a pending change file that raises versions, on a manifest version that differs from `.changes/release.toml`, on a version that differs from what the change files consumed since the project's release produce, and on a change after the release that no change file names; each message names `run reman release prepare in a pull request`. `release prepare` runs the check of the changes since the last release, as before.
