# Ecosystems, package managers and registries

An **ecosystem** is a language and its manifest format: it reads versions and dependencies, writes new versions, and
brings the tool commands that don't depend on a package manager. A **package manager** builds on one ecosystem: it
finds workspaces, reads and writes lock files, reads registry versions, runs installs and package scripts, and plans
uploads. A **registry** is where uploads go: it looks versions up and reads an upload's failure. Each is served by a
[worker](workers.md); the official ones:

| Ecosystem | Prefix | Package managers | Registry (default of the package managers) | Worker |
|---|---|---|---|---|
| `rust` | `rs` | `cargo` | `crates.io` | `reman-rust` |
| `typescript` | `ts` | `pnpm`, `npm` | `npm` (registry.npmjs.org) | `reman-typescript` |
| `dotnet` | `dotnet` | `dotnet` | `nuget` (nuget.org) | `reman-dotnet` |

crates.io is the only Cargo registry in 1.0. Other ecosystems, such as typeport's duplex protocols and typedef
schemas, come from their own catalogs. Uploads are described in [configuration.md](configuration.md#publication).

## Package discovery

| Language | Packages and versions | Internal dependencies |
|---|---|---|
| Rust (Cargo) | Members of a declared Cargo workspace, or the package itself when its `Cargo.toml` has no `[workspace]`, as Cargo treats a single crate. Uses `package.version`, including an inherited workspace version, whose crates form a [version group](#version-groups). | Path dependencies, plus paths named through relative `[env]` entries in the root `.cargo/config.toml`. Development dependencies and references outside shipping sources affect tests only. |
| TypeScript (pnpm, npm) | Packages matched by `pnpm-workspace.yaml`, or by the `workspaces` of `package.json` for npm; without either, the package itself. Version from `package.json`. | `workspace:` (pnpm), `link:`, and `file:` specifiers, local `overrides` (pnpm), and dependencies named after a package of the workspace (npm). `dependencies`, `peerDependencies`, and `optionalDependencies` are release dependencies; `devDependencies` are test-only. |
| .NET (dotnet) | With a solution (`.slnx` or `.sln`) in the workspace folder, the folder of each project it lists; otherwise each immediate child folder of the workspace containing projects below it, and the workspace folder itself for the projects directly in it, as `dotnet` builds a lone project. Uses the first `<Version>` in its projects or `Directory.Build.props`, else that of the nearest `Directory.Build.props` above it, whose packages then form a [version group](#version-groups). A solution in the package folder names the package, else its single project, else the folder. | `ProjectReference`, also through an inherited folder property such as `$(Repository)libs/core/Core.csproj`, and source paths expressed through such properties. For each of `Directory.Build.props`, `Directory.Build.targets` and `Directory.Packages.props`, MSBuild imports the nearest file above a project. Those files and their imports are inputs of the project's package, so a change to one counts for every package whose projects import it. Projects below `tests/`, in a folder named `tests`, or with `<IsTestProject>true</IsTestProject>` are test-only. |
| Versioned by history (such as typeport's `duplex` and `schema`) | A folder of a `model.<extension>` and its `.history`, either the workspace itself or each child folder. | None. The newest version the history records (the last heading of the newest `.history/M.notes`) supplies the read-only `major.minor` version, which the definition tool records. A heading marked `(open)` is a version that can still change. |

A normal local dependency of a project must resolve to a package in a declared
workspace. References to shared folders outside every package make those
folders inputs of the reading package. `target`, `node_modules`, `bin`, and
`obj` are build output and never affect package changes, even if tracked.

## Selecting a package manager

A workspace uses the package manager `[languages.<language>] package-manager` names, else the only locked one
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

`release prepare` writes the versions of a workspace's released packages through its ecosystem and package manager.
Cargo rewrites `Cargo.lock` once for all of them.

Rust writes a crate's own `package.version`, or, for a crate with `version.workspace = true`, the workspace's
`[workspace.package] version`, once for all the crates inheriting it. It also rewrites every version requirement of a
path dependency on a released crate, in `[workspace.dependencies]` and in the dependency tables of the crates (including
`[target.<cfg>.*]`), preserving its operator and number of parts: `=0.1.0` becomes `=0.2.0`, `^0.1.0` becomes `^0.2.0`,
`0.1` becomes `0.2`. A range such as `>=0.1, <0.3` stays when it accepts the new version and is an error otherwise.

### Version groups

Packages that release at one version form a **version group**. An ecosystem makes the packages whose version lives
in one field a group: Rust the crates inheriting a workspace's version (`<workspace>/Cargo.toml [workspace.package]
version`), .NET the packages taking their version from one `Directory.Build.props` above them. The root `reman.toml`
declares groups across languages:

```toml
[version-groups.typeport]
projects = ["rs/*", "ts/@typeport/*", "dotnet/Typeport.*"]
```

`projects` are globs over project IDs. A project belongs to at most one declared group, and a group that matches no
project is an error. An ecosystem's group whose projects a declared group matches joins it with all its packages, so
its shared field is written once; projects of one ecosystem group in two declared groups are an error. Projects
versioned by their history can't be in a declared group.

The group's projects release in lockstep, like changesets' fixed groups and cargo-release's shared version: a change
reaching one of them reaches every project of the group (as a dependency's change reaches its dependents), and each of
them takes the group's highest level, including projects no change file names. A group named only `none` releases
nothing.

`reman plan`, `reman check` and `release prepare` refuse a group whose projects are at different versions before
anything is written, naming each project and version, and a plan that can't give the group one version.

Packages of a group without `[project]`, such as private test crates, take the group's new version in `Cargo.lock`.
reman's own crates are one group (see the root [`reman.toml`](../reman.toml)).
