# Writing a worker

A worker is a program built on `reman-worker`, with a feature per kind it serves, and no default features:

```toml
[dependencies]
reman-worker = { version = "1", features = ["ecosystem"] }   # also "package-manager", "registry", "vcs", "host"
reman-es-core = "1"
```

A feature compiles that kind's trait methods on `Worker`, its serving code and its protocol (`reman-protocol-provider`
with the same feature); a worker never compiles reman's side of the protocols. It implements the traits of the kinds
it serves and registers them:

| Kind | Trait | Crate | What it provides |
|---|---|---|---|
| ecosystem | `Ecosystem` with `VersionScheme` and optionally `PackageDiscovery` | `reman-es-core` | `name` (`[workspace] language`), `prefix` of package IDs, `task_defaults`, `check_options` of `[languages.<name>]`; `write_versions`, `has_open_version`, `read_imports`, `lock_command`, `version_file`; `find_workspaces` and `packages` |
| package manager | `PackageManager` (a `PackageDiscovery`) with an optional `LockFileHandler` | `reman-pm-core` | `name`, its `ecosystem`, `build_folders`, `detect`, its default `registry`, `publish_plan`, `package_file_name`, `task_defaults`; `lock_files`, `lock_changes`, `parse_registry_packages`, `update_command`, `write_versions` into lock files |
| registry | `Registry` | `reman-pm-core` | `name`, `token_variables`, `token_origins`, `authorization`, `identity_variables`, `has_version`, `classify_failure` |
| version control | `VersionControl` and `Checkout` | `reman-vcs-core` | `name`, `open`; the workdir, revisions, ancestry, changed paths, file texts and histories, tags, status, tracked paths, the remote |
| host | `Host` and `RemoteRepository` | `reman-host-core` | `name`, `find_repository`, `token_variables`, `token_origins`, `authorization`, `connect`; tags, releases and assets |

Calls that read files are fallible and return the error rather than a fallback value. Workers never write files or
run commands: `write_versions` writes through a `FileEditor`, which reman shows under `--dry-run` and writes otherwise,
and a package manager's `publish_plan` returns the commands, the files reman writes before them and the paths it
removes first. A registry's or host's requests that need its token go through the `AuthorizedClient` reman passes in;
anonymous ones may use their own `HttpClient`.

This ecosystem treats each folder containing a `VERSION` file below its workspace as a package:

```rust
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{
    Ecosystem, FileEditor, FileTree, Package, PackageDiscovery, VersionChange, VersionScheme,
};

pub struct Plain;

impl Ecosystem for Plain {
    fn name(&self) -> &str {
        "plain"
    }

    fn prefix(&self) -> &str {
        "plain"
    }

    fn version_scheme(&self) -> &dyn VersionScheme {
        self
    }

    fn discovery(&self) -> Option<&dyn PackageDiscovery> {
        Some(self)
    }
}

impl PackageDiscovery for Plain {
    fn find_workspaces(&self, _tree: &FileTree<'_>, _repository_files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        let mut packages = Vec::new();

        for file in tree.files(workspace, |path| path.ends_with("VERSION")) {
            let path = file.parent().context("VERSION is in a folder")?.to_path_buf();
            let version = std::fs::read_to_string(tree.root().join(&file))?;

            packages.push(Package {
                name: path.file_name().context("a package has a name")?.to_string_lossy().into(),
                path,
                version: Some(version.trim().to_owned()),
                version_group: None,
                dependencies: Vec::new(),
                references: Vec::new(),
                is_private: false,
                binary: false,
                library: true,
            });
        }

        Ok(packages)
    }
}

impl VersionScheme for Plain {
    fn write_versions(&self, changes: &[VersionChange<'_>], edits: &mut dyn FileEditor) -> Result<()> {
        for change in changes {
            edits.write(&change.package.path.join("VERSION"), format!("{}\n", change.version));
        }

        Ok(())
    }
}
```

## Default tasks

`task_defaults` returns a `DefaultTaskTable`, usually parsed from a TOML file of the crate:

```rust
fn task_defaults(&self) -> Result<DefaultTaskTable> {
    DefaultTaskTable::parse(include_str!("tasks.toml"))
}
```

```toml
# [repository.<key>] runs once at the root, [workspace.<key>] once per workspace of the ecosystem.
[workspace.check]
suite = "lint"
run = "plain check {packages}"
select = { all = "--all", each = "--package {name}" }
```

## The program

```rust
use std::process::ExitCode;

use reman_worker::Worker;

fn main() -> ExitCode {
    Worker::new().ecosystem(Plain).serve()
}
```

`Worker` takes any number of each kind its features enable (`ecosystem`, `package_manager`, `registry`,
`version_control`, `host`) and serves the protocols of the kinds it has at least one of; `reman-worker`'s `Describe`
lists them with what it serves through each, which `reman workers catalog` records. It runs each kind's calls on a
`HandlerThread` of that kind's own and streams the results of a batch as it produces them, so a trait method may block
as long as one entry of its batch takes (see [threads, health checks and timeouts](workers.md#threads-health-checks-and-timeouts)).
A repository installs the program from a catalog (see
[distribution.md](distribution.md)); `reman workers catalog` writes a catalog of local binaries for trying one out:

```sh
cargo build --release -p plain-worker
reman workers catalog --version 0.1.0 --output target/catalog target/release/plain-worker
reman workers update --catalog plain=target/catalog/reman-catalog.json   # [catalogs] names `plain`
reman workers install
```

## Testing

In this repository, `reman-test-support` (not published) creates repositories in temporary folders with version control
and a host in memory and runs reman's workers in the test's process (`RepositoryFixture::with_workers(vec![("plain",
Worker::new().ecosystem(Plain))])`), with helpers to load, check and prepare releases. A worker in a test's process
serves with `serve_stream` and `PanicPolicy::Continue`, since the default policy's exit would end the test.
`reman-worker-test-support`, published for workers in other repositories too, tests a worker's program:
`TestWorker::start(name, binary)` starts the binary as reman does, in a temporary folder as the repository root
(`start_in` takes a folder the test prepares); `list_protocols` and `list_names` show what it describes, and `call` and
`collect` send it a message of `reman-protocol-client` and return its response or the items of a stream. Each official
worker in `apps/` has such a test, and depends on nothing that adds features to its build. A worker's traits are tested
directly, without a process.

```rust
use reman_protocol_client::ecosystem_client::{self, CheckOptions};
use reman_schema::reman::Options;
use reman_worker_test_support::TestWorker;

#[test]
fn should_serve_plain() {
    let worker = TestWorker::start("plain", env!("CARGO_BIN_EXE_plain")).unwrap();

    assert_eq!(worker.list_protocols(), ["reman-ecosystem 1.0"]);

    let response = worker
        .call::<ecosystem_client::Reman, _, _>(CheckOptions {
            ecosystem: "plain".into(),
            options: Options { text: String::new() },
        })
        .unwrap();

    assert_eq!(response.problem, None);
}
```
