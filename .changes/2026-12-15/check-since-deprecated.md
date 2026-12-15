---
rs/reman-cli: minor
---

`reman check --since` was the name of `--base` in reman 0.1 and remained available as a hidden alias. It is now listed
in `reman check --help` as deprecated and warns when used: use `--base`. It will be removed in reman 2.0.
