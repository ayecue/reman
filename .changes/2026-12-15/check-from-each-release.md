---
rs/reman-cli: patch
rs/reman-core: patch
---

`reman check` counts each project's changes from its last release: the commit that changed its version in
`.changes/release.toml` or added its entry, or that consumed a change file naming it. Editing other lines of the
record, such as removing the entry of a removed project, no longer changes the base for every project; previously,
that could make `check` miss changes before the edit. `reman impact` and the tasks' `--since` without a revision count
from the newest of these releases.
