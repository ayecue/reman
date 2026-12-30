# reman

reman is a release manager for repositories containing packages in several languages. It discovers packages in Cargo,
pnpm, npm and .NET workspaces, assigns versions from change files to packages marked as projects, updates their
changelogs and manifests, uploads them to crates.io, npm and NuGet, publishes GitHub releases with their assets, and
runs configured lint, test, generate and build tasks in dependency order. Tasks can be restricted to packages changed
since a release and their dependents.

```sh
cargo install reman-cli      # the `reman` command (or `cargo binstall reman-cli` for the release binary)
reman init                   # without reman.lock, first runs `reman workers update` and `reman workers install`;
                             # then writes reman.toml files, changelogs and the first release record to review
reman check                  # configuration, versions, change files, and changes without a change file
reman change rs/core:minor -m "Parse comments."
reman release prepare        # versions, changelogs and the release record of the pending changes
reman release publish        # uploads to registries, tags and releases the released apps on the host
reman lint --since           # the lint tasks of the packages changed since the release
```

File-oriented commands edit only working-tree files. They never stage, commit, push, or create local tags.
`--dry-run` prints file diffs without writing them. Task commands execute the configured shell commands.
`release publish` runs the package managers' upload commands and uses the host's API; it doesn't tag the local
repository or push HEAD. The global `--root` option accepts any folder inside the repository and defaults to the
current folder.

## Workers

reman has no built-in ecosystem, package manager, registry, version control or host. Each is provided by a **worker**, a
program reman starts when a command first needs it and communicates with over its standard input and output. reman's own
release ships five workers, which its catalog lists:

| Worker | Serves |
|---|---|
| `reman-rust` | the ecosystem `rust`, the package manager `cargo`, the registry `crates.io` |
| `reman-typescript` | the ecosystem `typescript`, the package managers `npm` and `pnpm`, the registry `npm` |
| `reman-dotnet` | the ecosystem `dotnet`, the package manager `dotnet`, the registry `nuget` |
| `reman-git` | the version control `git` |
| `reman-github` | the host `github` |

The root `reman.toml` names the catalogs to take workers from; `reman workers update` writes the versions and SHA-256
of their binaries into `reman.lock`, which the repository commits, and `reman workers install` downloads them. No
other command downloads anything. Tokens never reach a worker: reman sends a registry's or host's authenticated
requests for it, only to the origins the worker declares. See [workers.md](docs/workers.md).

## Documentation

- [Configuration and commands](docs/configuration.md): `reman.toml`, change files, checks, releases, publication,
  tasks, dependency versions, `init`.
- [Ecosystems, package managers and registries](docs/ecosystems.md): what the official workers discover, write, run
  and upload.
- [Workers](docs/workers.md): the five worker kinds and their protocols, the worker lifecycle, tokens and requests.
- [Writing a worker](docs/writing-workers.md): the traits, a worker program, tests.
- [Distributing workers](docs/distribution.md): catalogs, `reman.lock`, the `reman workers` commands, the store.
- [Releasing reman](docs/releasing.md): its crates' versions, the release workflow with its binaries, workers and
  catalog, trusted publishing, and how reman's own repository runs the workers of its commit.

## Crates

```text
reman-cli ──► reman-core ──► reman-worker-manager ──► reman-protocol-client ──┐
                   │                   │                                      ├──► reman-schema ──► reman-es-core
                   └───────────────────┴──► reman-http                        │
reman-worker ──► reman-protocol-provider (a feature per kind) ────────────────┘
     └──► reman-es-core, and per feature reman-pm-core, reman-vcs-core, reman-host-core, reman-http

The protocol crates build on typeport's duplex-client and duplex-provider; reman-worker-manager on
duplex-client-driver-worker, and reman-worker on duplex-provider-driver-worker.

apps/reman-rust ─────── reman-worker + reman-es-rust, reman-pm-cargo
apps/reman-typescript ─ reman-worker + reman-es-typescript, reman-pm-npm, reman-pm-pnpm
apps/reman-dotnet ───── reman-worker + reman-es-dotnet, reman-pm-dotnet
apps/reman-git ──────── reman-worker + reman-vcs-git (gix)
apps/reman-github ───── reman-worker + reman-host-github
```

| Crate | Purpose |
|---|---|
| `reman-cli` | The `reman` command. |
| `reman-core` | The repository model, graph, change files, release plan, checks, publication, task selection and configuration, and the clients of the five worker kinds. |
| `reman-worker-manager` | Catalogs, `reman.lock`, the store of installed workers, and a run's worker processes and the requests they send through reman. |
| `reman-schema` | The Rust bindings of the schema `reman` the protocols share, which `typeport generate` writes, and their conversions to reman's types. |
| `reman-protocol-client` | reman's side of the five worker protocols, generated. |
| `reman-protocol-provider` | A worker's side of the five worker protocols, generated; a feature per kind (`ecosystem`, `package-manager`, `registry`, `vcs`, `host`), none by default. |
| `reman-worker` | A worker program serving the kinds its features enable: `Worker::new().ecosystem(..).registry(..).serve()`. |
| `reman-http` | HTTPS requests, origins and the retry policy. |
| `reman-es-core`, `reman-pm-core`, `reman-vcs-core`, `reman-host-core` | The traits a worker implements, and version control and a host in memory for tests. |
| `reman-es-*`, `reman-pm-*`, `reman-vcs-git`, `reman-host-github` | The implementations the official workers compose; not published. |
| `reman-rust`, `reman-typescript`, `reman-dotnet`, `reman-git`, `reman-github` | The official workers, released as binaries; not published. |
| `reman-worker-test-support` | Tests of a worker's program: `TestWorker` starts its binary as reman does. |
| `reman-test-support`, `reman-test-worker`, `reman-cli-test` | Test repositories, workers, and command-line tests; not published. |

## Development

reman builds on [typeport](https://github.com/ayecue/typeport)'s `duplex-client` and `duplex-provider` crates for the
worker protocols, from crates.io.

reman manages its own repository: the root [`reman.toml`](reman.toml) declares the Cargo workspace and its projects,
and `cargo reman` (an alias of `cargo run -p reman-cli --`) runs it. A core that changes a protocol can't talk to
released workers, so reman's own repository always runs the workers built from the same commit:
`scripts/install-workers.sh` builds them, lists them in a catalog of `file://` URLs and installs them. Its
`reman.lock` is therefore ignored by Git; other repositories commit theirs.

```sh
scripts/install-workers.sh   # after a checkout or a change to a worker
cargo reman check
cargo reman lint             # nightly rustfmt, clippy -D warnings, the protocol histories and bindings, dependency versions
scripts/check-crate-graph.sh # the workers link only their kinds' provider side, reman only the client side
cargo reman test             # cargo-nextest
cargo reman show reman-cli
```

The `histories` and `bindings` lint tasks run the `typeport` command, which
`cargo install typeport-cli --version 1.0.1 --locked` installs. op-lint, a naming and comment linter, runs separately
from its own checkout: `cargo run --manifest-path ../op-lint/Cargo.toml -p op-lint -- --root "$PWD"`.

## License

[MIT](LICENSE)
