# Ecosystems and package managers

An **ecosystem** (`reman-es-*`) is a language and its manifest format: it reads versions and dependencies, writes
new versions, and brings the tool commands that don't depend on a package manager. A **package manager**
(`reman-pm-*`) builds on one ecosystem: it finds workspaces, reads and writes lock files, reads registry versions and
runs installs and package scripts. A package manager depends on its ecosystem, never the other way, so a new package
manager is a new crate and nothing else changes.

| Ecosystem | Prefix | Package managers |
|---|---|---|
| `rust` (`reman-es-rust`) | `rs` | `cargo` (`reman-pm-cargo`) |
| `typescript` (`reman-es-typescript`) | `ts` | `pnpm` (`reman-pm-pnpm`), `npm` (`reman-pm-npm`) |
| `dotnet` (`reman-es-dotnet`) | `dotnet` | `dotnet` (`reman-pm-dotnet`) |

`reman-cli` links these in through its default features (`rust`, `typescript`, `dotnet`). Other ecosystems, such as
typeport's duplex protocols and typedef schemas, run in [workers](workers.md).

## Package discovery

| Language | Packages and versions | Internal dependencies |
|---|---|---|
| Rust (Cargo) | Members of a declared Cargo workspace. Uses `package.version`, including an inherited workspace version, whose crates form a [version group](#version-groups). | Path dependencies, plus paths named through relative `[env]` entries in the root `.cargo/config.toml`. Development dependencies and references outside shipping sources affect tests only. |
| TypeScript (pnpm, npm) | Packages matched by `pnpm-workspace.yaml`, or by the `workspaces` of `package.json` for npm; version from `package.json`. | `workspace:` (pnpm), `link:`, and `file:` specifiers, local `overrides` (pnpm), and dependencies named after a package of the workspace (npm). `dependencies`, `peerDependencies`, and `optionalDependencies` are release dependencies; `devDependencies` are test-only. |
| .NET (dotnet) | Each immediate child folder of the workspace containing projects below it. Uses the first `<Version>` in its projects or `Directory.Build.props`. The solution names the package, else its single project, else the folder. | `ProjectReference` and source paths expressed through inherited folder properties. Projects below `tests/` or with `<IsTestProject>true</IsTestProject>` are test-only. |
| Versioned by history (such as typeport's `duplex` and `schema`) | A folder of a `model.<extension>` and its `.history`, either the workspace itself or each child folder. | None. The newest version the history records (the last heading of the newest `.history/M.notes`) supplies the read-only `major.minor` version, which the definition tool records. A heading marked `(open)` is a version that can still change. |

A normal local dependency of a project must resolve to a package in a declared
workspace. References to shared folders outside every package make those
folders inputs of the reading package. `target`, `node_modules`, `bin`, and
`obj` are build output and never affect package changes, even if tracked.

## Selecting a package manager

A workspace uses the package manager `[languages.<language>] package-manager` names, else the only registered one
of its ecosystem, else the one whose files it has: `pnpm-workspace.yaml` or `pnpm-lock.yaml` for pnpm,
`package-lock.json` for npm, or the `packageManager` field of `package.json`. Two detected package managers are an
error naming both.

## Default tasks

Ecosystems and package managers provide default tasks. A task with the same key in `reman.toml` overrides individual
default fields; unoverridden default tasks run after configured tasks.

| Ecosystem or package manager | Tasks |
|---|---|
| rust | `rustfmt` and `clippy` (lint), `unit` (nextest `--lib --bins`), `doc` (doc tests of libraries), `integration` (nextest `--test '*'`) |
| typescript | `build`, `unit` (the `test` script) and `typecheck`, as package scripts |
| pnpm | `install`; scripts run as `pnpm -r run --if-present <script>` |
| npm | `install`; scripts run as `npm run --if-present --workspaces <script>` |
| dotnet (ecosystem) | `csharpier` (lint, repository); no default test command |
| dotnet (package manager) | `dotnet-tools` (install, `dotnet tool restore`) |

The rustfmt default runs the stable toolchain; a repository with nightly-only `rustfmt.toml` options overrides it,
as reman's own [`reman.toml`](../reman.toml) does.

## Writing versions

`release prepare` writes the versions of a workspace's released packages with one call to its ecosystem and one to
its package manager (`VersionScheme::write_versions` and `LockFileHandler::write_versions`): Cargo rewrites
`Cargo.lock` once for all of them, and a worker receives one message each.

Rust writes a crate's own `package.version`, or, for a crate with `version.workspace = true`, the workspace's
`[workspace.package] version`, once for all the crates inheriting it. It also rewrites every version requirement of a
path dependency on a released crate, in `[workspace.dependencies]` and in the dependency tables of the crates (including
`[target.<cfg>.*]`), keeping its operator and number of parts: `=0.1.0` becomes `=0.2.0`, `^0.1.0` becomes `^0.2.0`,
`0.1` becomes `0.2`. A range such as `>=0.1, <0.3` stays when it accepts the new version and is an error otherwise.

### Version groups

Packages whose version lives in one field form a **version group**: the Rust ecosystem puts the crates inheriting a
workspace's version into the group `<workspace>/Cargo.toml [workspace.package] version`. The group's projects release
in lockstep, like changesets' fixed groups and cargo-release's shared version: a change reaching one of them reaches
every project of the group (as a dependency's change reaches its dependents), and each of them takes the group's
highest level, including projects no change file names. A group named only `none` releases nothing.

`reman plan`, `reman check` and `release prepare` still refuse a plan that can't give the group one version, naming
the projects and their versions. That leaves the groups whose versions don't come from one field: projects of a
group whose current versions differ, and projects whose history decides their version (a version that `typeport
commit` recorded can't be raised).

Packages of the group without `[project]`, such as private test crates, take the group's new version in
`Cargo.lock`. reman's own crates are one group (see the root [`reman.toml`](../reman.toml)).
