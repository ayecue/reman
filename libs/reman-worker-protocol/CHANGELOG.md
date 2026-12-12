# reman-worker-protocol

## 0.2.0 · 2026-12-12

### Patch changes

- reman-cli, reman-core: In pull-request versioning, `reman check` without `--base` requires the prepared state of the main branch: it fails on a pending change file that raises versions, on a manifest version that differs from `.changes/release.toml`, on a version that differs from what the change files consumed since the project's release produce, and on a change after the release that no change file names; each message names `run reman release prepare in a pull request`. `release prepare` runs the check of the changes since the last release, as before.
- reman-cli, reman-core, reman-host-core, reman-host-github, reman-test-support: Pull-request versioning: with `[repository] versioning = "pull-request"`, a pull request raises the versions of its changes with `reman release prepare`, and `reman check --base <ref>` fails when the branch does not contain the base, when a version differs from what the base's release record and the branch's change files produce (named with the expected version), or when a changed project has no change file. `check --since` is now `--base`. `release publish` run again creates the missing GitHub release of a tag at HEAD, and stops on a tag outside the history of HEAD.

## 0.1.0 · 2026-12-11

First release.
