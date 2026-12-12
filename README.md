# reman

reman is a release manager for repositories containing packages in several languages. It discovers packages in Cargo,
pnpm, npm and .NET workspaces, assigns versions from change files to packages marked as projects, updates their
changelogs and manifests, publishes GitHub releases, and runs configured lint, test, generate and build tasks in
dependency order. Tasks can be restricted to packages changed since a release and their dependents.

```sh
cargo install reman-cli      # the `reman` command
reman init --dry-run         # proposes reman.toml files, changelogs and the first release record
reman check                  # configuration, versions, change files, and changes without a change file
reman change rs/core:minor -m "Parse comments."
reman release prepare        # versions, changelogs and the release record of the pending changes
reman release publish        # uploads to registries, tags and GitHub releases of the released apps
reman lint --since           # the lint tasks of the packages changed since the release
```

File-oriented commands read Git history in process and edit only working-tree files. They never stage, commit, push,
or create local tags. `--dry-run` prints file diffs without writing them. Task commands execute the configured shell
commands. `release publish` runs the registries' upload commands and uses the GitHub API; it doesn't tag the local
repository or push HEAD. The global `--root` option accepts any folder inside the repository and defaults to the
current folder.

## Documentation

- [Configuration and commands](docs/configuration.md): `reman.toml`, change files, checks, releases, publication,
  tasks, dependency versions, `init`.
- [Ecosystems and package managers](docs/ecosystems.md): what each language and package manager discovers, writes
  and runs by default.
- [Workers and the reman-worker protocol](docs/workers.md): ecosystems in their own programs, `[plugins]`.
- [Writing an ecosystem plugin](docs/plugins.md): the traits, a worker, a composed binary, tests.
- [Releasing reman](docs/releasing.md): its version group, `release publish` to crates.io and GitHub, the first
  publish from a local `.env`.
- [Distributing a worker](docs/distribution.md): release assets, `reman-plugin.json`, `source`, `reman.lock`, the
  `reman plugins` commands and the cache.

## Crates

The `reman` command is in `apps/reman-cli`, the crates it composes in `libs/`, each in a folder of its crate's name.

```text
reman-cli ──► reman-core ──► reman-es-core, reman-pm-core, reman-vcs-core, reman-host-core
   │
   ├─ rust ───────► reman-es-rust ◄── reman-pm-cargo
   ├─ typescript ─► reman-es-typescript ◄── reman-pm-pnpm, reman-pm-npm
   ├─ dotnet ─────► reman-es-dotnet ◄── reman-pm-dotnet
   ├─ git ────────► reman-vcs-git (gix)
   ├─ github ─────► reman-host-github (octocrab)
   └─ workers ────► reman-worker-client ──► reman-worker-protocol ◄── reman-worker
                                                  └──► typeport: duplex-core, duplex-driver-stream
```

| Crate | Purpose |
|---|---|
| `reman-core` | The repository model, graph, change files, release plan, checks, task selection and configuration; `Reman::builder()` registers the crates below at run time. |
| `reman-cli` | The `reman` command: `Cli::execute(Cli::builder())`, where `Cli::builder()` registers the crates of its features (`rust`, `typescript`, `dotnet`, `git`, `github`, `workers`, all default). |
| `reman-es-core` | The traits of an ecosystem (`Ecosystem`, `PackageDiscovery`, `VersionScheme`), its default tasks and the package model. |
| `reman-es-rust`, `reman-es-typescript`, `reman-es-dotnet` | The manifests, versions and default tasks of Rust, TypeScript and .NET. |
| `reman-pm-core` | The traits of a package manager (`PackageManager`, `LockFileHandler`), built on an ecosystem. |
| `reman-pm-cargo`, `reman-pm-pnpm`, `reman-pm-npm`, `reman-pm-dotnet` | Workspaces, lock files, registry versions and commands of Cargo, pnpm, npm and the dotnet CLI. |
| `reman-vcs-core`, `reman-vcs-git` | The `VersionControl` and `Checkout` traits, version control in memory for tests, and git through gix. |
| `reman-host-core`, `reman-host-github` | The `Host` trait, a host in memory for tests, and GitHub releases through octocrab. |
| `reman-worker-protocol` | The `reman-worker` protocol between reman and its workers: the bindings `typeport generate` writes from `protocols/reman-worker`, and conversions to reman's types. |
| `reman-worker` | A worker program that serves ecosystems and package managers: `Worker::new().ecosystem(..).serve()`. |
| `reman-worker-client` | The `[plugins]` loader, worker client, and ecosystem and package manager adapters that call a worker; release manifests, `reman.lock` and the cache of downloaded workers. |
| `reman-test-support` | Repositories in temporary folders for the tests of reman and of ecosystems. |
| `reman-worker-test` | The workers and tests of the protocol; private. |

## Plugins and workers

An ecosystem or package manager that reman doesn't link in runs in a worker: a native program serving the
`reman-worker` protocol on its standard input and output, named in the root `reman.toml`:

```toml
[plugins.typeport]
path = "target/debug/reman-typeport-worker"
build = "cargo build --quiet -p reman-typeport-worker"
ecosystems = ["schema", "duplex"]
```

A released worker is named by its release manifest instead, and `reman plugins install` downloads the binary that the
checked-in `reman.lock` pins:

```toml
[plugins.typeport]
source = "https://github.com/ayecue/typeport/releases/download/v0.1.0/reman-plugin.json"
ecosystems = ["schema", "duplex"]
```

reman starts it when it loads the repository, sends it the calls of a workspace or a release in one message each, and
stops it when the run ends. typeport's duplex protocols and typedef schemas are served this way. A binary can also link
ecosystems in by composing `reman-cli`. See [workers.md](docs/workers.md) and [plugins.md](docs/plugins.md).

## Development

reman builds on [typeport](https://github.com/ayecue/typeport)'s `duplex-core` and `duplex-driver-stream` for the
worker protocol. **Temporary:** until typeport 0.1.0 is on crates.io, the root `Cargo.toml` takes typeport's crates
from a typeport checkout next to this one through `[patch.crates-io]`:

```text
workspace/
  reman/       this repository
  typeport/    git clone https://github.com/ayecue/typeport
```

When typeport 0.1.0 is published, deleting the `[patch.crates-io]` table is the only change. reman depends on
typeport's published crates by version only; typeport in turn will manage its releases with a released reman, and its
duplex and schema plugins for reman move into typeport's main branch then.

reman manages its own repository: the root [`reman.toml`](reman.toml) declares the Cargo workspace and its
projects, and `cargo reman` (an alias of `cargo run -p reman-cli --`) runs it.

```sh
cargo reman check
cargo reman lint     # nightly rustfmt, clippy -D warnings, the protocol history and bindings, dependency versions
cargo reman test     # cargo-nextest
cargo reman show reman-cli
```

The `histories` and `bindings` lint tasks run the `typeport` command from the typeport checkout. op-lint, a
naming and comment linter, runs separately from its own checkout:
`cargo run --manifest-path ../op-lint/Cargo.toml -p op-lint -- --root "$PWD"`.

## License

[MIT](LICENSE)
