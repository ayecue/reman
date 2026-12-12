use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use reman_es_core::{
    DefaultTaskTable, FileEditor, FileTree, Package, PackageDiscovery, PathExt, SlashPath,
    VersionChange,
};
use reman_pm_core::{LockChange, LockFileHandler, PackageManager, RegistryPackage};
use reman_worker_protocol::client::{
    CreateUpdateCommand, Detect, Discovery, FindWorkspaces, ListLockFiles, ReadLockChanges,
    ReadPackages, ReadRegistryPackages, WriteLockVersions,
};

use super::description::PackageManagerEntry;
use super::process::WorkerProcess;

pub struct RemotePackageManager {
    process: Arc<WorkerProcess>,
    entry: PackageManagerEntry,
}

impl RemotePackageManager {
    pub fn new(process: Arc<WorkerProcess>, entry: PackageManagerEntry) -> Self {
        RemotePackageManager { process, entry }
    }

    fn build_folders(tree: &FileTree<'_>) -> Vec<String> {
        tree.build_folders().to_vec()
    }
}

impl PackageManager for RemotePackageManager {
    fn name(&self) -> &str {
        &self.entry.name
    }

    fn ecosystem(&self) -> &str {
        &self.entry.ecosystem
    }

    fn build_folders(&self) -> Vec<String> {
        self.entry.build_folders.clone()
    }

    fn detect(&self, _root: &Path, workspace: &Path) -> Result<bool> {
        let message = Detect {
            package_manager: self.entry.name.clone().into(),
            workspace: workspace.to_slash().into(),
        };

        self.process
            .call("Detect", message)?
            .map_err(|failure| self.process.convert_failure(failure))
    }

    fn lock_file_handler(&self) -> Option<&dyn LockFileHandler> {
        self.entry
            .lock_files
            .then_some(self as &dyn LockFileHandler)
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        Ok(self.entry.task_defaults.clone())
    }
}

impl PackageDiscovery for RemotePackageManager {
    fn find_workspaces(&self, tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let message = FindWorkspaces {
            discovery: Discovery::PackageManager {
                name: self.entry.name.clone(),
            },
            build_folders: Self::build_folders(tree).into(),
            files: files
                .iter()
                .map(|file| file.to_slash())
                .collect::<Vec<_>>()
                .into(),
        };

        Ok(self
            .process
            .call("FindWorkspaces", message)?
            .map_err(|failure| self.process.convert_failure(failure))?
            .into_iter()
            .map(|path| path.to_native_path())
            .collect())
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        Ok(self
            .process
            .call(
                "ReadPackages",
                ReadPackages {
                    discovery: Discovery::PackageManager {
                        name: self.entry.name.clone(),
                    },
                    build_folders: Self::build_folders(tree).into(),
                    workspace: workspace.to_slash().into(),
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))?
            .into_iter()
            .map(reman_worker_protocol::client::Package::into_package)
            .collect())
    }
}

impl LockFileHandler for RemotePackageManager {
    fn lock_files(&self, workspace: &Path) -> Result<Vec<PathBuf>> {
        let message = ListLockFiles {
            package_manager: self.entry.name.clone().into(),
            workspace: workspace.to_slash().into(),
        };

        Ok(self
            .process
            .call("ListLockFiles", message)?
            .map_err(|failure| self.process.convert_failure(failure))?
            .into_iter()
            .map(|path| path.to_native_path())
            .collect())
    }

    fn lock_changes(&self, lock: &Path, before: &str, after: &str) -> Result<Vec<LockChange>> {
        Ok(self
            .process
            .call(
                "ReadLockChanges",
                ReadLockChanges {
                    package_manager: self.entry.name.clone().into(),
                    lock: lock.to_slash().into(),
                    before: before.to_owned().into(),
                    after: after.to_owned().into(),
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))?
            .into_iter()
            .map(reman_worker_protocol::client::LockChange::into_change)
            .collect())
    }

    fn parse_registry_packages(&self, text: &str) -> Result<Vec<RegistryPackage>> {
        self.process
            .call(
                "ReadRegistryPackages",
                ReadRegistryPackages {
                    package_manager: self.entry.name.clone().into(),
                    text: text.to_owned().into(),
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))?
            .into_iter()
            .map(|package| Ok(package.into_package()?))
            .collect()
    }

    fn update_command(
        &self,
        lock: &str,
        packages: &[(&str, String)],
        depth: usize,
    ) -> Result<Option<Vec<String>>> {
        self.process
            .call(
                "CreateUpdateCommand",
                CreateUpdateCommand {
                    package_manager: self.entry.name.clone().into(),
                    lock: lock.to_owned().into(),
                    packages: packages
                        .iter()
                        .map(
                            |(name, version)| reman_worker_protocol::client::RegistryPackage {
                                name: (*name).to_owned(),
                                version: version.clone(),
                            },
                        )
                        .collect::<Vec<_>>()
                        .into(),
                    depth: u32::try_from(depth)?,
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))
    }

    fn write_versions(
        &self,
        changes: &[VersionChange<'_>],
        edits: &mut dyn FileEditor,
    ) -> Result<()> {
        let writes = self
            .process
            .call(
                "WriteLockVersions",
                WriteLockVersions {
                    package_manager: self.entry.name.clone().into(),
                    build_folders: Self::build_folders(&edits.tree()).into(),
                    changes: changes
                        .iter()
                        .map(reman_worker_protocol::client::VersionChange::from_change)
                        .collect::<Vec<_>>()
                        .into(),
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))?;

        for write in writes {
            edits.write(&write.path.to_native_path(), write.text);
        }

        Ok(())
    }
}
