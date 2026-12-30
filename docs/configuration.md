# Configuration and commands

## Configuration

reman discovers every non-ignored `reman.toml` below the repository root. Build
output is excluded. Unknown configuration keys are errors. reman's own
[`reman.toml`](../reman.toml) is an example.

| Table | Location and purpose |
|---|---|
| `[catalogs]` | Root only. Names and URLs of the [catalogs](distribution.md) whose workers `reman workers update` locks, such as `reman = "https://github.com/ayecue/reman/releases/latest/download/reman-catalog.json"`. Without it, reman's own catalog. |
| `[repository]` | Root only, once. `vcs` names the version control (`"git"`), `host` the host (`"github"`; without it, the host whose worker recognizes the remote `origin`, which also names the hosted repository). It sets the release `tag` template (default `{name}/v{version}`), the `changes` folder (default `.changes`) and `versioning` (`"release"` or `"pull-request"`). `{name}` and `{version}` are substituted in tags. |
| `[repository.project]` | Root defaults for every project's `changelog` and `skip`. |
| `[languages.<language>]` | Root settings of a language: `publish = true` to upload its released packages in `release publish`, `package-manager` when the files of a workspace don't decide it, `registry` when its packages go elsewhere than the package manager's default registry, package `select` strings, and `[tasks]` over the ones the ecosystem and package manager bring. Other keys are the ecosystem's own: for a language versioned by its history (such as typeport's duplex and schema), `lock` is the command `release prepare` runs to lock released versions; `{folders}` expands to the folders it locks. |
| `[version-groups.<name>]` | Root only. `projects` are globs over project IDs, such as `["rs/*", "ts/@scope/*", "dotnet/Scope.*"]`, whose projects release at one version: see [version groups](ecosystems.md#version-groups). |
| `[workspace]` | Declares the `language`, the name or prefix of an ecosystem a worker serves, such as `"rust"`, `"typescript"` or `"dotnet"`. `prefix` replaces the language prefix in package IDs to distinguish identical package names across workspaces of that language. `development = true` forbids projects in a fixture/test-only workspace. The root file can declare a workspace too, for a Cargo workspace or a single package at the repository root; its `[tasks]` stay the repository's, and `[languages.<language>.tasks]` add tasks to the workspace. |
| `[[workspace]]` | Instead of `[workspace]`: the workspaces of several languages in one folder, such as a Cargo, a pnpm and a .NET workspace at the root, one table each. A file declaring several has no `[tasks]` of its own unless it declares a `[project]`. |
| `[workspace.project]` | Overrides project defaults for that workspace. |
| `[project]` | Marks a discovered package as versioned; in the root file, the package at the root, such as a single crate. The root's `[tasks]` stay the repository's. `kind` is required: `app` for a program, `site` for a page deployed from main, or `library` for code or definitions. |
| `[tasks]` | Tasks of the file's most specific role: repository, workspace, or project. A file can declare both a workspace and its own package. |

Project settings:

| Key | Meaning |
|---|---|
| `release` | Apps are tagged and released on the host by default; `false` disables that. Sites and libraries are never host releases. |
| `latest` | Marks the one released app whose release becomes the repository's latest on the host. |
| `tag` | Overrides the repository tag template for a released app. |
| `uses` | IDs or unique names of projects this project ships or builds when manifests do not express the dependency. |
| `changelog` | Changelog path relative to the project; built-in default `CHANGELOG.md`. |
| `skip` | Glob patterns relative to the project whose changes do not require a release. The built-in default is an empty array. reman's own root `reman.toml` sets `tests/**` and `README.md`. |
| `assets` | Released apps only: globs relative to the repository root of files `release publish` uploads to the app's release, named by their file name. Files Git ignores count, since assets are usually build output. |
| `prebuilt` | `true` for a package whose file is built elsewhere, such as an npm package or a NuGet tool carrying binaries: `release publish` uploads it only from its file in `--packages` and never packs it from its sources; without the file, publication stops before uploading anything. Cargo uploads crates from their sources, so a prebuilt crate can't be published. |

Project defaults inherit in this order: repository, nearest workspace, then
project. A set value replaces the inherited value; in particular, `skip`
replaces the entire array rather than appending to it. Language tasks are merged
into same-key workspace tasks field by field, with `env` merged by key;
`enabled = false` disables a task. `reman show <project>` prints the
resolved settings, their originating files, and dependencies.

Packages without `[project]` still participate in dependency graphs and tasks,
but are not versioned or released. IDs have the form `<language>/<name>`, such
as `rs/reman-core` or `ts/web-app`, or `<prefix>/<name>` in a workspace
with a `prefix`, such as `schema/settings`; a unique package name is accepted
wherever an ID is expected.

## Change files

Pending changes are Markdown files in `.changes/pending/` (or the configured
changes folder):

```markdown
---
rs/reman-core: minor
web-app: patch
---

`check` names the change file of a project it reports.
```

Each front-matter entry is `project:level`; levels are `major`, `minor`,
`patch`, and `none`. One file can name multiple projects. A change that increments
a version requires a note; `none` records a change that needs no release and may
have an empty note. The first paragraph of a note is its title, at most 100
characters, which the changelogs of dependent projects repeat; details follow
after a blank line. For a language versioned by its history, the level must match
the version change of the newest heading in `.history/M.notes` since the last
release.

```sh
reman change rs/reman-core:minor web-app:patch -m "Description"
reman change web-app:none -m "" --dry-run
```

Preparation moves consumed files into `.changes/YYYY-MM-DD/`; subsequent
releases on that date use `-2`, `-3`, and so on. `.changes/release.toml` records
all project versions. A change Markdown file directly in `.changes/` is an
error because it is neither pending nor released.

## Checks and change attribution

```sh
reman check [--base REV]
```

Checks cover configuration/package consistency, valid versions and change
files, release tag uniqueness, at most one `latest` app, required changelogs,
development-workspace constraints, and whether every changed project requiring
a release is named by a pending change file. Every normal dependency or `uses`
target shipped by a project must itself be a project.

Each project's changes count from its last release: the newest commit on the first-parent history of HEAD that
changed its version in `.changes/release.toml` or added its entry, or that consumed a change file naming it, such as a
`none` one. A merged pull request is one commit there. Editing other lines of the record, such as removing the entry
of a removed project, does not change any project's release. A project absent from the record and a file belonging to
no package use the repository's last release as their base: the newest of the projects' last releases. `reman impact`
and the tasks' `--since` without `REV` also use that release; without a committed release record, it is HEAD.
`--base REV` selects another base for change-file coverage, such as the branch a pull request merges into; a project's
last release stays its base when it follows `REV`. The diff includes uncommitted and untracked files. In
[pull-request versioning](#pull-request-versioning), `--base` checks the version raise of the pull request.

- A file belongs to the innermost package containing it, or to packages that
  read its folder.
- Change files, `reman.toml`, project changelogs, and build output do not
  trigger release requirements.
- `skip` excludes files from release requirements only; test changes still
  count for task selection with `--since`.
- Lockfile changes are attributed to packages whose resolved dependency
  closure changed.

## Pull-request versioning

With `versioning = "pull-request"` in `[repository]`, each pull request raises the versions of its own changes: its
author writes the change files and runs `reman release prepare` in the branch, which commits the versions, the
changelogs, the release record and the consumed change files with the pull request. Merging it publishes the new
versions (`reman release publish` on the main branch).

`reman check --base origin/main`, run on the head of the pull request, then fails when:

- **the branch is not up to date**: the head of `origin/main` is not in the history of HEAD. Rebase the branch onto
  the base or merge the base into it; the other checks wait until it is.
- **a version differs from the raise its changes produce.** The check recomputes the raise as `release prepare`
  computes it, dependents and version groups included, from the release record of the base and the change files of
  the pull request: the files it consumed, which `release prepare` moved into a dated folder of `.changes/` that the
  base lacks, and the pending ones. It names the project, its version and the expected version, for example
  ``rs/reman-core is 0.1.1, expected 0.1.2: origin/main records 0.1.1 and the branch's changes raise it `patch`; run
  `reman release prepare` on top of origin/main`` after another pull request raised the same project first. A raised
  project also needs its version in the release record and its changelog section, and a change file that raises a
  version may not stay pending.
- **a changed project has no change file**, as without pull-request versioning. A file whose only difference from the
  base is the version raise, such as a manifest version, a dependency requirement or a lock file entry, doesn't count.

A pull request that needs no release passes without `release prepare`: a pending change file that names its projects
`none` releases nothing, and a pull request that changes no project needs none. A project the base's record doesn't
name yet is noted, not checked. A base without a release record, as for the pull request that adopts reman, gives
each project the version of its manifest there, read by the same workers from the base's files, as its record would
have; a project without a package at the base is new. In the default `release` versioning, `check` behaves as described above with or
without `--base`, and so does the check `release prepare` runs first.

Without `--base`, as on the main branch and before publishing, `check` requires the prepared state of a branch whose
every change came through a prepared pull request, and names `run reman release prepare in a pull request` as the fix.
It fails when:

- a pending change file raises versions;
- a manifest version differs from `.changes/release.toml`;
- a version differs from the one its release produces: the record before its release commit, raised by the change files
  consumed since. The release commit of a project is the newest commit on the first-parent history of HEAD that
  changed its record entry; a merged pull request is one commit there. Each release counts with the version groups
  and dependencies of its own commit, so changing them later doesn't make its versions wrong;
- a project changed after its [last release](#checks-and-change-attribution), and neither a change file consumed since
  nor a pending one names it.
  As in a pull request, a file whose only difference is a version raise doesn't count.

To redo a stale raise, commit the raise on its own: rebase onto the base, drop that commit, and run
`reman release prepare` again.

## Release planning and preparation

`reman plan` prints the pending release without editing files.

```sh
reman release prepare [--dry-run] [--date YYYY-MM-DD] [--no-check]
```

Preparation runs `check` first unless `--no-check` is given. The changelog date
defaults to today in UTC. `--dry-run` prints the plan, all proposed file diffs
and the lock commands without writing or running anything.

For all pending change files, preparation:

1. Bumps each named project by its highest requested level; `none` does not
   change its version. A `major` bump of a 0.x version produces 1.0.0.
2. Gives every transitive dependent through normal dependencies or `uses` at
   least a patch bump, and every project of a [version group](ecosystems.md#version-groups) the group's highest
   level. Each project moves once.
3. Writes manifest and lockfile versions where the language supports it, and the version requirements of path
   dependencies on released packages. Projects of a [version group](ecosystems.md#version-groups), such as Cargo
   crates inheriting `[workspace.package] version`, release together at the group's highest level.
4. Adds `## <version> · <date>` changelog sections. A project's section has the
   notes of the change files that name it, grouped by change level. Under
   `Dependencies`, it lists the titles of the other changes with the direct or
   transitive dependency they were made in, and the direct dependencies released
   without changes of their own. Versions are omitted for dependencies in the
   project's own version group. A project released only with its group has "No
   changes in this package."
5. Moves every consumed change file into the dated release folder and writes
   the release record.
6. After writing the files, locks the released versions that are still open.
   For each language with released projects whose newest version is open, it
   runs that language's `lock` command once at the repository root, with
   `{folders}` replaced by their folders, each after the folders it imports
   (the `imports` its ecosystem reads, such as `use` lines); a language's command runs after the
   commands of the languages it imports from. A failed command stops preparation
   with the command and its output. Preparation refuses to release an open
   version when the language has no `lock`.

A repository of typeport's duplex protocols and typedef schemas, served by typeport's worker,
uses the following configuration. `--with-imports` also locks open versions of imported schemas, including schemas
omitted from the release, and `--root` finds them below `schemas/`:

```toml
[languages.duplex]
lock = "typeport lock --with-imports --root schemas {folders}"

[languages.schema]
lock = "typeport lock --with-imports --root schemas {folders}"
```

`check` doesn't report open versions; they are normal between releases.

## Publication

```sh
reman release publish [--dry-run] [--draft] [--offline] [--env-file PATH] [--packages FOLDER]
                      [--registry NAME]... [--host]
```

Publication first uploads packages to registries, then tags and releases apps on the host.

**Registries.** For a language whose root `[languages.<language>]` sets `publish = true`, publication uploads every
released, non-private project (Cargo's `publish = false`, npm's `"private": true`, .NET's `IsPackable=false` and test
projects) whose current version matches the release record and that its registry lacks. The registry is
`[languages.<language>] registry`, else the package manager's: crates.io for Cargo, npm's registry for npm and pnpm,
nuget.org for dotnet. The package manager plans the upload of a workspace's absent packages, in dependency order, and
reman runs the commands:

| Package manager | Commands |
|---|---|
| cargo | `cargo publish --locked --package …` once for the workspace, with `CARGO_TARGET_DIR=target/publish`; Cargo orders the crates and waits for each to reach the index |
| pnpm, npm | per package `pnpm pack` (or `npm pack`) `--pack-destination <output>`, so that `workspace:` versions and `publishConfig` apply, then `npm publish <tarball>`: with `--userconfig` of an `.npmrc` that reads `NODE_AUTH_TOKEN` when a token is set, and with `--provenance` when the CI provides an identity (`ACTIONS_ID_TOKEN_REQUEST_URL`, npm's trusted publishing), else with `--provenance=false`, so that a package's `publishConfig.provenance` doesn't fail a run without one; with both, the token uploads and the identity attests the package. |
| dotnet | per package `dotnet pack <project> -c Release -o <output>` of its one packable project, whose package ID is the package's name, then `dotnet nuget push <nupkg> --source https://api.nuget.org/v3/index.json --skip-duplicate --api-key $NUGET_API_KEY`, the key inserted by reman and logged by name |

Lookups: the crates.io sparse index, npm's registry without its cache (`Cache-Control: no-cache`), nuget.org's flat
container. The first release of a project is its current version: a `0.1.0` that `reman init` recorded uploads as
`0.1.0`, without a version bump.

After a failed upload step reman looks the packages up again: a version the registry reports it has already (npm's
`E409`, NuGet's `409 … already exists`) counts as published; a crates.io rate limit waits for the time crates.io names
and uploads what it still lacks; a failure after which the registry has the packages continues; any other failure
stops publication, and running it again uploads only the absent packages.

`--packages <folder>` uploads a released package from its file in the folder instead of packing it: `<name>-<version>`
`.tgz` as `npm pack` names it (`@scope/name` as `scope-name`), `<Id>.<version>.nupkg`. A file no released package
names is an error, so a wrong folder can't publish nothing. Cargo uploads crates from their sources, so a `.crate`
file is an error naming the crate. A project with `prebuilt = true` uploads only from its file: a run without it stops before
uploading anything and names the file it needs.

**Host.** Publication uses the host `[repository]` names, such as GitHub. For each released app whose current version
matches the release record and whose tag does not already exist, publication creates an annotated tag at HEAD
through the host's API and then creates its release from the matching changelog
section. The tag is created even for `--draft`. The configured `latest` app
becomes the repository's latest release. A tag that names HEAD without a release, such as one a run created before it
stopped, gets its release. A tag that names an earlier commit of HEAD's history marks a version
released before and is skipped. A tag that names a commit outside HEAD's history, or that the host has and the
checkout lacks, stops publication with an error. Then reman uploads the app's `assets` that its release lacks; an
asset of the same name stays, never replaced. A pattern that matches no file stops publication before anything is
uploaded.

**One part at a time.** `--registry NAME` (repeatable) uploads only to those registries, and `--host` creates the
host's tags, releases and assets; with either, a run does only what they select, and without both, everything. A
registry that no released package publishes to is an error. Each part checks only its own tokens, so a workflow can
give each step its token, such as a crates.io token that a trusted-publishing exchange makes and that expires after
30 minutes:

```yaml
- uses: rust-lang/crates-io-auth-action@v1
  id: crates-io
- run: reman release publish --registry crates.io
  env:
    CARGO_REGISTRY_TOKEN: ${{ steps.crates-io.outputs.token }}
- uses: NuGet/login@v1
  id: nuget
  with:
    user: ${{ secrets.NUGET_USER }}
- run: reman release publish --registry nuget --registry npm --packages target/release-packages
  env:
    NUGET_API_KEY: ${{ steps.nuget.outputs.NUGET_API_KEY }}
- run: reman release publish --host
  env:
    GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
```

A run again after a failure uploads only what a registry still lacks, so each step can be rerun alone.

**Tokens.** Uploads need the registry's token: `CARGO_REGISTRY_TOKEN` for crates.io, `NODE_AUTH_TOKEN` or `NPM_TOKEN`
for npm (none with the CI's identity; a token takes precedence when both are set, so a package npm's trusted publishing can't
create yet uploads from CI with a token), `NUGET_API_KEY` for NuGet; the host needs its token (`GITHUB_TOKEN` or
`GH_TOKEN`, with contents-write permission). `--env-file .env` reads them from a `NAME=value` file over the environment
(an empty value defers to the environment, and a variable that is empty in both counts as unset); reman refuses a file that git tracks. A real run checks every token before
uploading anything and names the absent ones; so does a dry run with `--env-file`, while a dry run without one only
notes them.

Tokens never reach a worker. Workers start without any token variable in their environment, and a registry or host
worker sends authenticated requests through reman: reman sets `Authorization` only for a request to an origin the
registry or host declares (scheme, host and port, HTTPS except on the local host), refuses a worker's own
`Authorization` header, and sends a file body from disk. The commands reman runs itself (`cargo publish`,
`npm publish`, `dotnet nuget push`) get the registry's token in each of its token variables, never as an argument
except NuGet's key. See [workers.md](workers.md#tokens-and-requests).

**Modes.** Without `--dry-run`, HEAD must exist on the host. Publication refuses a dirty
working tree because otherwise HEAD would not include the prepared files.
`--dry-run` uploads and creates nothing
and only warns about a dirty tree, then prints the upload commands and what it would create. `--offline` makes no
network requests: it checks only local tags, counts every package as absent from its registry, and doesn't resolve the
hosted repository, so a dry run needs no remote. Without `--offline`, both modes look the versions up in the registries
and query the host's tags; unauthenticated reads of a private repository can make existing tags appear missing. A
real publication cannot be created with `--offline`.

Both modes print a JSON array of publications with `id`, `name`, `version`,
`tag`, `path`, `language`, `latest` (the configured `latest` app), and `is_new`
for downstream build pipelines. An app whose tag and release already exist at HEAD is listed
with `is_new: false` and nothing is created for it, so a repeated run at the
same commit, such as a retried pipeline, lists the same apps. An app whose tag
names an earlier commit is not listed. A repeated run also skips the versions the registries already have.

## Tasks

| Command | Suite behavior |
|---|---|
| `reman install` | Runs the `install` suite. |
| `reman lint` | Runs lint `run` commands. |
| `reman format` | Runs lint `fix` commands. |
| `reman test [SUITE...]` | Runs `unit` and `integration` by default, and the suites it names, such as `e2e`. |
| `reman generate` | Runs the `generate` suite, then `build`: rewrites generated files such as protocol bindings, then rebuilds the packages and programs that read them. With `--since`, only for changed packages and their dependents. |
| `reman run <SUITE>...` | Runs any named suites. |

Ecosystems and package managers provide default tasks, such as rustfmt, clippy and nextest for Rust, the `build`,
`test` and `typecheck` package scripts and `pnpm install` for TypeScript, and csharpier and `dotnet tool restore`
for .NET. A task with the same key in `reman.toml` overrides individual default fields; unoverridden default tasks run
after configured tasks. `script = "<name>"` instead of `run` runs a package script through the workspace's package
manager, such as `pnpm {packages} run --if-present <name>`.

All task commands accept repeatable `--task KEY` and `--language LANGUAGE`
filters, `--dry-run` to print commands, and `--no-fail-fast` to run every
selected task before returning failure. `--since [REV]` restricts coverage to
changed packages and their dependents; omitting `REV` uses the last release.

```toml
[tasks.clippy]
suite = "lint"
run = "cargo clippy {packages} --all-targets -- -D warnings"
fix = "cargo clippy {packages} --fix --allow-dirty"
cwd = "tools"               # relative to the declaring file
env = { KEY = "value" }
select = { all = "--workspace", each = "-p {name}" }
packages = "library"       # or "all"
after = ["rustfmt"]
language = "rust"          # repository task filter
enabled = true
```

Repository tasks run once at the root, workspace tasks once per workspace after
their dependencies, and project tasks once per project. Commands use POSIX
shell syntax and run through `sh -c` with the configured environment; on
Windows that is Git for Windows' `usr\bin\sh.exe`. Its folder is appended to
`PATH` so that its `link.exe` does not shadow MSVC's. `REMAN` names the running
reman executable for nested reman commands: on Windows, a nested `cargo run` of
reman fails because Cargo cannot replace the running executable.

For workspace tasks, `{packages}` expands to `select.all`, or under `--since`
to `select.each` for each covered package below the task's working directory.
`{name}` is replaced inside `select.each`. Tasks with no covered packages are
skipped. `after` puts every step of the named tasks before this task.

## Dependency versions

`reman dependencies check` fails when the lock files of one language resolve a registry package to several
semver-compatible versions (versions with another major, or another minor of a `0.x`, are separate). Each workspace's
binaries use only its own lock file, so a drift isn't a bug, but a library is then tested with versions the programs
using it don't ship with.

`reman dependencies update [NAME...]` updates older versions in every lock file (or only in packages `NAME`) to the
newest compatible registry version, at least the newest version in any lock file, and repeats until the lock files
agree. When an exact requirement prevents an update, as with the `wasm-bindgen` crates, the next round updates its
dependents too. `--dry-run` prints the first round's commands. Rust uses `cargo update --package NAME@VERSION`.

## Inspection and initialization commands

| Command | Purpose |
|---|---|
| `reman show <project>` | Resolved settings, origins, and dependencies. |
| `reman graph [--all] [--dot]` | Project dependency graph; `--all` includes development packages and test edges, `--dot` emits Graphviz. |
| `reman impact [--since REV]` | IDs of packages changed since the release or `REV`, plus dependents. |
| `reman init [--kind KIND=PATTERN]... [--dev PATTERN]... [--dry-run]` | Writes missing configuration, initial version files and changelogs, and the first release record for review. Without `reman.lock` it first runs `reman workers update` and `reman workers install`; with `--dry-run` it names those commands instead. |
| `reman workers update [NAME...]`, `install`, `list`, `catalog` | The workers `reman.lock` pins: see [distribution.md](distribution.md). |

`init` discovers workspaces, and
uses `app` for packages building programs and `library` otherwise. Patterns
match an ID, package name, or folder glob; the first `--kind` match wins.
Development workspaces and `--dev` matches get no `[project]`. A private
manifest also gets no `[project]` unless an explicit `--kind` pattern matches
it. .NET packages are private when every project is test-only (including
`IsTestProject`) or sets `<IsPackable>false</IsPackable>`. Running `init` again
fills only what is missing: new files, and in an existing `reman.toml` the workspaces it lacks (one more makes them
all `[[workspace]]`) and the `[project]` of a package that only such a workspace brings, such as a single crate at the
root. A workspace whose packages a workspace of its language already reads, declared or added before it in any
folder, is omitted, such as one for the fixtures below a development workspace; one that would read a package of
another language's workspace is omitted and listed for review. Other content in an existing file is unchanged.
