# reman-test-support

## 1.3.2 · 2026-12-30

### Dependencies

- Update `reman-protocol-client` 2.0.0 to 2.1.0, `reman-core` 2.0.0 to 2.0.1, `reman-protocol-provider` 2.0.0 to 2.1.0, `reman-vcs-core` 1.3.0 to 1.4.0, `reman-worker` 2.0.0 to 2.0.1, `reman-worker-manager` 2.0.0 to 2.1.0 with the following changes:
  - `reman check` reads the binary files of past releases correctly.
- Update `reman-dotnet` 2.0.0 to 2.0.1, `reman-rust` 2.0.0 to 2.0.1, `reman-typescript` 2.0.0 to 2.0.1.

## 1.3.1 · 2026-12-30

### Dependencies

- Update `reman-pm-cargo` 1.3.0 to 1.3.1.
- Update `reman-pm-core` 1.3.0 to 2.0.0, `reman-schema` 1.3.0 to 2.0.0, `reman-protocol-client` 1.3.0 to 2.0.0, `reman-dotnet` 1.3.0 to 2.0.0, `reman-rust` 1.3.0 to 2.0.0, `reman-typescript` 1.3.0 to 2.0.0, `reman-protocol-provider` 1.3.0 to 2.0.0, `reman-worker` 1.3.0 to 2.0.0, `reman-worker-manager` 1.3.0 to 2.0.0 with the following changes:
  - reman and its workers use typeport 1.0, and every worker protocol is now at 2.0.
- Update `reman-pm-npm` 1.3.0 to 1.3.1 with the following changes:
  - Publishing to npm uses only the authentication that reman sends.
- Update `reman-core` 1.3.0 to 2.0.0 with the following changes:
  - Changelogs list the changes of dependencies by title instead of copying their notes.
  - reman and its workers use typeport 1.0, and every worker protocol is now at 2.0.
  - `reman check` accepts past releases after version groups or dependencies change.

## 1.3.0 · 2026-12-23

### Patch changes

- reman-cli, reman-dotnet, reman-git, reman-github, reman-rust, reman-typescript, reman-core, reman-protocol-client, reman-protocol-provider, reman-schema, reman-worker, reman-worker-manager, reman-worker-test-support: reman and its workers use typeport 0.6. The protocols are unchanged, so workers built with reman 1.2 keep working. Crates that use typeport's `duplex` and `typecast` crates together with reman's need 0.6 of them. The generated `attach_dispatch` functions take the dispatch as `&Rc<T>` instead of `Rc<T>`.

## 1.2.0 · 2026-12-15

### Patch changes

- reman-cli, reman-core: `reman check` counts each project's changes from its last release: the commit that changed its version in
  `.changes/release.toml` or added its entry, or that consumed a change file naming it. Editing other lines of the
  record, such as removing the entry of a removed project, no longer changes the base for every project; previously,
  that could make `check` miss changes before the edit. `reman impact` and the tasks' `--since` without a revision count
  from the newest of these releases.
- reman-cli: `reman check --since` was the name of `--base` in reman 0.1 and remained available as a hidden alias. It is now listed
  in `reman check --help` as deprecated and warns when used: use `--base`. It will be removed in reman 2.0.
- reman-dotnet, reman-es-dotnet: Changes to `Directory.Build.props`, `Directory.Build.targets` or `Directory.Packages.props`, and to the files they
  import, now count for each .NET package whose projects import them, in `reman check`, `reman impact` and tasks using
  `--since`. `GetPathOfFileAbove` imports find the file they name rather than always `Directory.Build.props`.
- reman-cli, reman-core: `reman init` no longer proposes a workspace for packages already read by a declared workspace in a parent folder, such
  as fixtures below a development workspace. Previously, the resulting overlapping workspaces caused an "is a package of
  both" error.

## 1.1.1 · 2026-12-14

### Patch changes

- reman-cli, reman-core, reman-worker-manager: `reman check --base` accepts the pull request that adopts reman and prepares its first release: when the base has no
  release record, the versions of its manifests provide the starting versions, so a prepared version group no longer
  conflicts and version-only edits of manifests and lock files no longer need a change file. A branch that did not run
  `reman release prepare` still fails, naming the versions it expects.
- reman-cli, reman-core: `reman init` no longer adds a workspace that would read the packages of another workspace in the same folder, which made
  the next command fail; it lists the workspaces it omits for review. Workspaces of different packages in one folder are
  still added. The error for a package that two workspaces read names both workspaces' languages, and messages about a
  workspace's package manager name the root folder `.`.

## 1.1.0 · 2026-12-14

### Minor changes

- `reman release publish --registry <name>` (repeatable) uploads only to those registries, and `--host` creates the tags,
  releases and assets on the host, so a workflow can publish each registry with its own short-lived token. A project with
  `prebuilt = true` uploads only from its file in `--packages` and is never packed from its sources.

### Patch changes

- reman-cli, reman-dotnet, reman-rust, reman-typescript, reman-core, reman-es-dotnet, reman-es-rust, reman-pm-cargo, reman-pm-dotnet, reman-pm-npm, reman-pm-pnpm: `reman init` finds a repository whose single package is at its root: a crate without a Cargo workspace, an npm or pnpm
  package without workspaces, or a lone .NET project. The root `reman.toml` may now declare that package's `[project]`.
  Running `init` again adds only missing settings, such as workspaces or `[repository]`, to an existing `reman.toml`.
  Without `reman.lock`, `init` first locks and installs the workers.
- reman-cli, reman-typescript, reman-core, reman-pm-core, reman-pm-npm, reman-pm-pnpm, reman-protocol-client, reman-protocol-provider, reman-worker: An npm token now takes precedence over the CI's identity, so a package that npm's trusted publishing can't create yet
  can be published from CI with a token. With both set, the token uploads the package and the identity adds its
  provenance. An empty token or identity variable counts as unset everywhere. Without an identity, npm publishes with
  provenance off, so a package's `publishConfig.provenance` no longer stops a publish from a local machine. reman 1.0 with
  the new npm worker publishes as it did before.
- reman-cli, reman-core, reman-es-core, reman-worker, reman-worker-manager, reman-worker-test-support: `reman workers install` replaces an installed worker binary that differs from `reman.lock` and says so, and installing a
  development build of a worker removes its other development builds. The new `reman-worker-test-support` crate supports
  testing worker programs in other repositories. Messages name the root folder `.`, and `reman show` marks an unset
  setting as reman's default.

## 1.0.0 · 2026-12-14

### Major changes

- Ecosystems, package managers, registries, version control and hosts now run in workers. This adds the `reman-worker`,
  `reman-ecosystem`, `reman-package-manager`, `reman-registry`, `reman-vcs` and `reman-host` protocols, the shared
  `reman` schema, and the official `reman-rust`, `reman-typescript`, `reman-dotnet`, `reman-git` and `reman-github`
  workers. It also adds worker catalogs, `reman.lock` format 2, the `reman workers update`, `install`, `list` and
  `catalog` commands, and `[repository] vcs` and `host`. The public bindings are `reman-schema`, `reman-protocol-client`
  and `reman-protocol-provider`. Calls have timeouts and stream batch results; request retries report their waits.
  `[plugins]`, `reman plugins` and `reman-plugin.json` were removed; there is no migration from 0.x.

### Patch changes

- reman-cli, reman-dotnet, reman-typescript, reman-core, reman-es-dotnet, reman-pm-core, reman-pm-dotnet, reman-pm-npm, reman-pm-pnpm: `release publish` uploads packages to npm and NuGet, with npm provenance in CI and duplicate skipping for NuGet;
  `[languages.<language>] registry` selects another registry. After an upload failure, reman checks registry versions
  again and uploads only packages still missing from the registry. `--packages <folder>` uploads prebuilt package files. A
  .NET solution's projects are packages, and packages can inherit their version from a `Directory.Build.props` above them.
- reman-cli, reman-core, reman-host-github, reman-http, reman-pm-cargo, reman-worker, reman-worker-manager: Tokens never reach workers. reman sends authenticated registry and host requests only to declared origins, rejects a
  worker's own `Authorization` header, and removes token variables from worker environments. Requests are retried after
  rate limits and server errors; `GET` and `HEAD` are also retried after connection resets and timeouts.
- reman-cli, reman-core: `[version-groups.<name>] projects = [globs]` releases projects from any language at one version. `[[workspace]]`
  declares workspaces of several languages in one folder, and `[project] assets` uploads files to an app's release.
  reman's release includes binaries for eight targets, its workers, their catalog and `SHA256SUMS`; `cargo binstall
  reman-cli` installs the binary.

## 0.2.0 · 2026-12-12

### Patch changes

- reman-cli, reman-core: In pull-request versioning, `reman check` without `--base` requires the prepared state of the main branch: it fails on a pending change file that raises versions, on a manifest version that differs from `.changes/release.toml`, on a version that differs from what the change files consumed since the project's release produce, and on a change after the release that no change file names; each message names `run reman release prepare in a pull request`. `release prepare` runs the check of the changes since the last release, as before.
- Pull-request versioning: with `[repository] versioning = "pull-request"`, a pull request raises the versions of its changes with `reman release prepare`, and `reman check --base <ref>` fails when the branch does not contain the base, when a version differs from what the base's release record and the branch's change files produce (named with the expected version), or when a changed project has no change file. `check --since` is now `--base`. `release publish` run again creates the missing GitHub release of a tag at HEAD, and stops on a tag outside the history of HEAD.

## 0.1.0 · 2026-12-11

First release.
