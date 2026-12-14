mod cargo_home;
mod lock;
mod registry;
mod workspace;

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
pub use cargo_home::CargoHome;
use lock::CargoLock;
pub use registry::CratesIndex;
use reman_es_core::{
    DefaultTaskTable, FileEditor, FileTree, Package, PackageDiscovery, VersionChange,
};
use reman_es_rust::CargoManifest;
use reman_pm_core::{
    LockChange, LockFileHandler, PackageManager, PublishPlan, PublishRequest, Registry,
    RegistryPackage,
};
use workspace::CargoWorkspace;

pub struct Cargo;

impl PackageManager for Cargo {
    fn name(&self) -> &str {
        "cargo"
    }

    fn ecosystem(&self) -> &str {
        "rust"
    }

    fn build_folders(&self) -> Vec<String> {
        vec!["target".to_owned()]
    }

    fn detect(&self, root: &Path, workspace: &Path) -> Result<bool> {
        Ok(root
            .join(workspace)
            .join(CargoManifest::FILE_NAME)
            .is_file())
    }

    fn lock_file_handler(&self) -> Option<&dyn LockFileHandler> {
        Some(self)
    }

    fn registry(&self) -> Option<&str> {
        Some(CratesIndex::CRATES_IO.name())
    }

    fn publish_plan(&self, request: &PublishRequest<'_>) -> Result<PublishPlan> {
        if request.registry != CratesIndex::CRATES_IO.name() {
            bail!("crates.io is the only registry Cargo publishes to");
        }

        if let Some(publish) = request
            .packages
            .iter()
            .find(|publish| publish.file.is_some())
        {
            bail!(
                "{}: Cargo uploads crates from their sources, so the package file can't be used",
                publish.package.name
            );
        }

        let packages = request
            .packages
            .iter()
            .map(|publish| publish.package)
            .collect::<Vec<_>>();

        CratesIndex::create_publish_plan(
            request.root,
            &CargoHome::find()?,
            request.workspace,
            &packages,
        )
    }

    /// Cargo uploads crates from their sources, so a plan containing this file fails.
    fn package_file_name(&self, package: &Package) -> Option<String> {
        Some(format!(
            "{}-{}.crate",
            package.name,
            package.version.as_deref()?
        ))
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        DefaultTaskTable::parse(include_str!("tasks.toml"))
    }
}

impl PackageDiscovery for Cargo {
    fn find_workspaces(&self, tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let mut workspaces = Vec::new();

        for file in files.iter().filter(|file| {
            file.file_name()
                .is_some_and(|name| name == CargoManifest::FILE_NAME)
        }) {
            let folder = file.parent().unwrap_or(Path::new("")).to_path_buf();

            if CargoManifest::read(tree.root(), &folder)?
                .workspace()
                .is_some()
            {
                workspaces.push(folder);
            }
        }

        Ok(workspaces)
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        CargoWorkspace::read(tree.root(), workspace)?.find_packages(tree)
    }
}

impl LockFileHandler for Cargo {
    fn lock_files(&self, workspace: &Path) -> Result<Vec<PathBuf>> {
        Ok(vec![workspace.join(CargoLock::FILE_NAME)])
    }

    fn lock_changes(&self, _lock: &Path, before: &str, after: &str) -> Result<Vec<LockChange>> {
        CargoLock::new(before).find_changes(&CargoLock::new(after))
    }

    fn parse_registry_packages(&self, text: &str) -> Result<Vec<RegistryPackage>> {
        CargoLock::new(text).registry_packages()
    }

    fn update_command(
        &self,
        lock: &str,
        packages: &[(&str, String)],
        depth: usize,
    ) -> Result<Option<Vec<String>>> {
        let mut arguments = vec!["cargo".to_owned(), "update".to_owned()];

        for package in CargoLock::new(lock).collect_registry_dependents(packages, depth)? {
            arguments.push("--package".to_owned());
            arguments.push(format!("{}@{}", package.name, package.version));
        }

        Ok(Some(arguments))
    }

    fn write_versions(
        &self,
        changes: &[VersionChange<'_>],
        edits: &mut dyn FileEditor,
    ) -> Result<()> {
        let mut locks = Vec::new();

        for workspace in changes.iter().flat_map(|change| change.workspaces) {
            for lock in LockFileHandler::lock_files(self, workspace)? {
                if !locks.contains(&lock) {
                    locks.push(lock);
                }
            }
        }

        for lock in locks {
            let Some(mut text) = edits.read(&lock)? else {
                continue;
            };
            let mut has_replacement = false;

            for change in changes {
                if let Some(replacement) = CargoLock::new(&text).replace_version(
                    &change.package.name,
                    change.previous,
                    change.version,
                )? {
                    text = replacement;
                    has_replacement = true;
                }
            }

            if has_replacement {
                edits.write(&lock, text);
            }
        }

        Ok(())
    }
}
