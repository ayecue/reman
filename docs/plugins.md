# Writing an ecosystem plugin

An ecosystem is a Rust type implementing the traits of `reman-es-core`; a package manager additionally implements
those of `reman-pm-core`. The same implementation runs linked into a reman binary or in a worker program.

## The traits

| Trait | Crate | What it provides |
|---|---|---|
| `Ecosystem` | `reman-es-core` | `name` (`[workspace] language`), `prefix` of package IDs, the `VersionScheme`, an optional `PackageDiscovery`, `task_defaults`, `check_options` of `[languages.<name>]` |
| `PackageDiscovery` | `reman-es-core` | `find_workspaces` (for `reman init`) and `packages` of a workspace: name, path, version, its `version_group` (the field it shares its version through, if any), dependencies, references |
| `VersionScheme` | `reman-es-core` | `source` (manifest or history), `write_versions` of a workspace's released packages, `has_open_version`, `read_imports`, `lock_command`, `version_file` |
| `PackageManager` | `reman-pm-core` | `name`, its `ecosystem`, `build_folders`, `detect`, the `LockFileHandler`, `task_defaults`; it is the `PackageDiscovery` of its ecosystem's workspaces |
| `LockFileHandler` | `reman-pm-core` | `lock_files`, `lock_changes`, `parse_registry_packages`, `update_command`, `write_versions` into lock files |

Calls that read files are fallible and return the error rather than a fallback value. Names are borrowed from the
implementation (`&str`), so a worker's ecosystems can carry names they read at run time.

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
    fn find_workspaces(&self, _tree: &FileTree<'_>, _files: &[PathBuf]) -> Result<Vec<PathBuf>> {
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

`write_versions` writes through the `FileEditor`, which includes earlier writes when reading a file during the same
operation; reman shows the edits as a diff under `--dry-run` and writes them otherwise.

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

## Running a plugin

**In a worker.** A binary crate depending on `reman-worker` registers the implementations and serves them:

```rust
use std::process::ExitCode;

use reman_worker::Worker;

fn main() -> ExitCode {
    Worker::new().ecosystem(Plain).serve()
}
```

A repository names the program in `[plugins.<name>]` (see [workers.md](workers.md)), and runs the published `reman`
unchanged. A plugin released with a `reman-plugin.json` manifest is named by its `source` instead (see
[distribution.md](distribution.md)).

**Linked in.** A binary crate depending on `reman-cli` composes it with the ecosystem. reman does not start a plugin
when all its ecosystems and package managers are linked into the binary:

```rust
use std::process::ExitCode;

use reman_cli::Cli;

fn main() -> ExitCode {
    Cli::execute(Cli::builder().ecosystem(Plain))
}
```

## Testing

`reman-test-support` creates repositories in temporary folders with version control and a host in memory
(`Fixture::with_ecosystems(|builder| builder.ecosystem(Plain))`), and helpers to load, check and prepare releases.
`reman-worker-test` in this repository tests an ecosystem through a worker against the same ecosystem in process; its
`round_trip` tests are a template for a plugin's own.

typeport's `tools/reman-plugins` (duplex and typedef definitions versioned by their history) is a complete example.
