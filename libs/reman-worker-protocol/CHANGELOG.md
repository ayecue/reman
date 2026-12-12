# reman-worker-protocol

## 0.2.0 · 2026-12-12

### Patch changes

- reman-cli, reman-core, reman-host-core, reman-host-github, reman-test-support: Pull-request versioning: with `[repository] versioning = "pull-request"`, a pull request raises the versions of its changes with `reman release prepare`, and `reman check --base <ref>` fails when the branch does not contain the base, when a version differs from what the base's release record and the branch's change files produce (named with the expected version), or when a changed project has no change file. `check --since` is now `--base`. `release publish` run again creates the missing GitHub release of a tag at HEAD, and stops on a tag outside the history of HEAD.

## 0.1.0 · 2026-12-11

First release.
