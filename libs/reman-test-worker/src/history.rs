use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use reman_es_core::{
    Command, DefaultTaskTable, Ecosystem, FileEditor, FileTree, Package, PackageDiscovery, PathExt,
    VersionChange, VersionScheme, VersionSource,
};

pub struct HistoryFake;

impl HistoryFake {
    /// Workspace `crash` panics after this file appears or `CRASH_WAIT` elapses.
    pub const CRASH_SIGNAL: &str = "crash-now";
    const CRASH_WAIT: Duration = Duration::from_secs(30);
    pub const MANIFEST: &str = "history.toml";
    pub const MARKER: &str = "history-workspace";

    fn read_manifest(root: &Path, package: &Package) -> Result<toml::Table> {
        let path = package.path.join(Self::MANIFEST);
        let text = std::fs::read_to_string(root.join(&path))
            .with_context(|| format!("reading {}", path.to_slash()))?;

        Ok(toml::from_str(&text)?)
    }
}

impl Ecosystem for HistoryFake {
    fn name(&self) -> &str {
        "history"
    }

    fn prefix(&self) -> &str {
        "hi"
    }

    fn version_scheme(&self) -> &dyn VersionScheme {
        self
    }

    fn discovery(&self) -> Option<&dyn PackageDiscovery> {
        Some(self)
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        DefaultTaskTable::parse(
            "[workspace.history-check]\nsuite = \"lint\"\nrun = \"history check\"\n",
        )
    }

    fn check_options(&self, options: &toml::Table) -> Result<()> {
        if let Some(key) = options.keys().find(|key| *key != "lock") {
            anyhow::bail!("unknown option `{key}`");
        }

        Ok(())
    }
}

impl PackageDiscovery for HistoryFake {
    fn find_workspaces(&self, _tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        Ok(files
            .iter()
            .filter(|file| file.file_name().is_some_and(|name| name == Self::MARKER))
            .filter_map(|file| file.parent().map(Path::to_owned))
            .collect())
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        if workspace.ends_with("crash") {
            let signal = tree.root().join(workspace).join(Self::CRASH_SIGNAL);
            let start = Instant::now();

            while !signal.exists() && start.elapsed() < Self::CRASH_WAIT {
                std::thread::sleep(Duration::from_millis(10));
            }

            panic!(
                "the history ecosystem stops at the workspace {}",
                workspace.to_slash()
            );
        }

        let mut packages = Vec::new();
        let mut folders = std::fs::read_dir(tree.root().join(workspace))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.join(Self::MANIFEST).is_file())
            .collect::<Vec<_>>();

        folders.sort();

        for folder in folders {
            let name = folder
                .file_name()
                .context("a package folder has a name")?
                .to_string_lossy()
                .into_owned();
            let mut package = Package {
                path: workspace.join(&name),
                name,
                version: None,
                version_group: None,
                dependencies: Vec::new(),
                references: Vec::new(),
                is_private: false,
                binary: false,
                library: true,
            };

            let manifest = Self::read_manifest(tree.root(), &package)?;
            let read_text = |key: &str| {
                manifest
                    .get(key)
                    .and_then(|value| value.as_str())
                    .map(ToOwned::to_owned)
            };

            package.version = read_text("version");
            package.version_group = read_text("group");
            packages.push(package);
        }

        Ok(packages)
    }
}

impl VersionScheme for HistoryFake {
    fn source(&self) -> VersionSource {
        VersionSource::History
    }

    fn write_versions(
        &self,
        _changes: &[VersionChange<'_>],
        _edits: &mut dyn FileEditor,
    ) -> Result<()> {
        Ok(())
    }

    fn has_open_version(&self, root: &Path, package: &Package) -> Result<bool> {
        Ok(Self::read_manifest(root, package)?
            .get("open")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false))
    }

    fn read_imports(&self, root: &Path, package: &Package) -> Result<Vec<String>> {
        Ok(Self::read_manifest(root, package)?
            .get("imports")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|import| import.as_str().map(ToOwned::to_owned))
            .collect())
    }

    /// Option `lock` contains the program and arguments; `{folders}` expands to the folders.
    fn lock_command(&self, options: &toml::Table, folders: &[PathBuf]) -> Result<Command> {
        let words = options
            .get("lock")
            .and_then(toml::Value::as_str)
            .context("[languages.history] has no `lock` command")?
            .split_whitespace()
            .collect::<Vec<_>>();
        let [program, arguments @ ..] = words.as_slice() else {
            anyhow::bail!("[languages.history] has an empty `lock` command");
        };
        let mut command = Command::new(program, PathBuf::new());

        for argument in arguments {
            command = match *argument {
                "{folders}" => command.arguments(folders.iter().map(|folder| folder.to_slash())),
                argument => command.argument(argument),
            };
        }

        Ok(command)
    }

    fn version_file(&self, _root: &Path, package: &Package) -> Result<Option<(PathBuf, String)>> {
        Ok(Some((
            package.path.join(Self::MANIFEST),
            "version = \"0.1.0\"\n".to_owned(),
        )))
    }
}
