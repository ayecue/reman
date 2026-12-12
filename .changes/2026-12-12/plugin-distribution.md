---
rs/reman-core: none
rs/reman-worker-client: none
rs/reman-cli: none
---

A plugin can name a released worker by the URL of its `reman-plugin.json` manifest (`source`) instead of a `path`.
`reman plugins update` pins the release's binaries and their SHA-256 in `reman.lock`, `reman plugins install`
downloads this platform's binary into the user's cache and checks it, and `reman plugins list` shows each plugin's
state. Other commands never download: they name the command to run.
