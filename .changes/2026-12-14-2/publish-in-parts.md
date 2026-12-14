---
rs/reman-cli: minor
rs/reman-core: minor
rs/reman-test-support: minor
---

`reman release publish --registry <name>` (repeatable) uploads only to those registries, and `--host` creates the tags,
releases and assets on the host, so a workflow can publish each registry with its own short-lived token. A project with
`prebuilt = true` uploads only from its file in `--packages` and is never packed from its sources.
