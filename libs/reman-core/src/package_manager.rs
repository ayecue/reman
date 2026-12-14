use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{Command, DefaultTaskTable, Package, PathExt, SlashPath};
use reman_protocol_client::package_manager_client::{
    self, CreatePublishPlan, CreateUpdateCommands, Detect, FindWorkspaces, ListLockFiles,
    NamePackageFiles, ReadLockChanges, ReadPackages, ReadRegistryPackages, WriteLockVersions,
};
use reman_schema::reman;
use reman_worker_manager::PackageManagerDescription;

use crate::edits::FileEditSet;
use crate::language::Language;
use crate::worker::WorkerHandle;

pub struct PackageManager {
    description: PackageManagerDescription,
    task_defaults: DefaultTaskTable,
    worker: WorkerHandle,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LockChange {
    Folder(PathBuf),
    Package(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryPackage {
    pub name: String,
    pub version: semver::Version,
}

/// `depth` is the number of dependent levels to update.
pub struct LockUpdateRequest {
    pub lock: PathBuf,
    pub packages: Vec<(String, String)>,
    pub depth: usize,
}

/// `removals` run before the first real upload; `files` are written before `steps`.
#[derive(Debug, Default)]
pub struct PublishPlan {
    pub removals: Vec<PathBuf>,
    /// Absolute paths in the output folder, with their text.
    pub files: Vec<(PathBuf, String)>,
    pub steps: Vec<PublishStep>,
}

#[derive(Debug)]
pub struct PublishStep {
    pub packages: Vec<String>,
    pub commands: Vec<Command>,
}

impl PackageManager {
    pub fn new(description: &PackageManagerDescription, worker: WorkerHandle) -> Result<Self> {
        Ok(PackageManager {
            task_defaults: DefaultTaskTable::parse(&description.task_defaults)
                .with_context(|| format!("the default tasks of {}", description.name))?,
            description: description.clone(),
            worker,
        })
    }

    pub fn name(&self) -> &str {
        &self.description.name
    }

    pub fn ecosystem(&self) -> &str {
        &self.description.ecosystem
    }

    /// Build-output folders, which package discovery skips.
    pub fn build_folders(&self) -> &[String] {
        &self.description.build_folders
    }

    pub fn has_lock_files(&self) -> bool {
        self.description.lock_files
    }

    /// The registry it publishes to unless `[languages.<name>] registry` names another.
    pub fn registry(&self) -> Option<&str> {
        self.description.registry.as_deref()
    }

    pub fn task_defaults(&self) -> &DefaultTaskTable {
        &self.task_defaults
    }

    /// Whether a lock file or the manifest of each workspace names the package manager.
    pub fn detect(&self, workspaces: &[PathBuf]) -> Result<Vec<bool>> {
        Ok(self
            .worker
            .call::<package_manager_client::Reman, _, _>(Detect {
                package_manager: self.name().to_owned().into(),
                workspaces: Self::to_slashes(workspaces).into(),
            })?
            .detections)
    }

    pub fn find_workspaces(
        &self,
        build_folders: &[String],
        files: &[PathBuf],
    ) -> Result<Vec<PathBuf>> {
        let response = self
            .worker
            .collect_stream::<package_manager_client::Reman, _, _>(FindWorkspaces {
                package_manager: self.name().to_owned().into(),
                build_folders: build_folders.to_vec().into(),
                files: Self::to_slashes(files).into(),
            })?;

        Ok(response
            .iter()
            .map(|workspace| workspace.path.to_native_path())
            .collect())
    }

    /// The packages of each workspace, in the order of `workspaces`.
    pub fn read_packages(
        &self,
        build_folders: &[String],
        workspaces: &[PathBuf],
    ) -> Result<Vec<Vec<Package>>> {
        let response = self
            .worker
            .collect_stream::<package_manager_client::Reman, _, _>(ReadPackages {
                package_manager: self.name().to_owned().into(),
                build_folders: build_folders.to_vec().into(),
                workspaces: Self::to_slashes(workspaces).into(),
            })?;

        Ok(response
            .into_iter()
            .map(|packages| {
                packages
                    .workspace
                    .packages
                    .into_iter()
                    .map(reman::Package::into_package)
                    .collect()
            })
            .collect())
    }

    pub fn list_lock_files(&self, workspaces: &[PathBuf]) -> Result<Vec<Vec<PathBuf>>> {
        let response = self
            .worker
            .call_reusable::<package_manager_client::Reman, _, _>(ListLockFiles {
                package_manager: self.name().to_owned().into(),
                workspaces: Self::to_slashes(workspaces).into(),
            })?;

        Ok(response
            .locks
            .iter()
            .map(|locks| Self::to_paths(locks))
            .collect())
    }

    /// For each lock file and its texts before and after, the folders and packages whose entries differ.
    pub fn read_lock_changes(
        &self,
        locks: &[(PathBuf, String, String)],
    ) -> Result<Vec<Vec<LockChange>>> {
        let response = self
            .worker
            .collect_stream_reusable::<package_manager_client::Reman, _, _>(ReadLockChanges {
                package_manager: self.name().to_owned().into(),
                locks: locks
                    .iter()
                    .map(|(path, before, after)| reman::LockComparison {
                        path: path.to_slash(),
                        before: before.clone(),
                        after: after.clone(),
                    })
                    .collect::<Vec<_>>()
                    .into(),
            })?;

        Ok(response
            .into_iter()
            .map(|lock| {
                lock.changes
                    .into_iter()
                    .map(|change| match change {
                        reman::LockChange::Folder { path } => {
                            LockChange::Folder(path.to_native_path())
                        }
                        reman::LockChange::Package { name } => LockChange::Package(name),
                    })
                    .collect()
            })
            .collect())
    }

    pub fn read_registry_packages(&self, locks: &[PathBuf]) -> Result<Vec<Vec<RegistryPackage>>> {
        let response = self
            .worker
            .collect_stream::<package_manager_client::Reman, _, _>(ReadRegistryPackages {
                package_manager: self.name().to_owned().into(),
                locks: Self::to_slashes(locks).into(),
            })?;

        response
            .into_iter()
            .map(|lock| {
                lock.packages
                    .into_iter()
                    .map(|package| {
                        Ok(RegistryPackage {
                            version: semver::Version::parse(&package.version).with_context(
                                || {
                                    format!(
                                        "{} {} is no semver version",
                                        package.name, package.version
                                    )
                                },
                            )?,
                            name: package.name,
                        })
                    })
                    .collect()
            })
            .collect()
    }

    /// In the order of `updates`; `None` where the package manager can't update the packages.
    pub fn create_update_commands(
        &self,
        updates: &[LockUpdateRequest],
    ) -> Result<Vec<Option<Command>>> {
        let response =
            self.worker
                .call::<package_manager_client::Reman, _, _>(CreateUpdateCommands {
                    package_manager: self.name().to_owned().into(),
                    updates: updates
                        .iter()
                        .map(|update| {
                            Ok(reman::LockUpdate {
                                lock: update.lock.to_slash(),
                                packages: update
                                    .packages
                                    .iter()
                                    .map(|(name, version)| reman::RegistryPackage {
                                        name: name.clone(),
                                        version: version.clone(),
                                    })
                                    .collect(),
                                depth: u32::try_from(update.depth)?,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?
                        .into(),
                })?;

        Ok(response
            .commands
            .into_iter()
            .map(|command| command.map(reman::Command::into_command))
            .collect())
    }

    /// Lock files without the packages' versions stay unchanged.
    pub fn write_lock_versions(
        &self,
        changes: &[reman_es_core::VersionChange<'_>],
        edits: &mut FileEditSet,
    ) -> Result<()> {
        let response =
            self.worker
                .call::<package_manager_client::Reman, _, _>(WriteLockVersions {
                    package_manager: self.name().to_owned().into(),
                    build_folders: edits.build_folders().to_vec().into(),
                    changes: changes
                        .iter()
                        .map(reman::VersionChange::from_change)
                        .collect::<Vec<_>>()
                        .into(),
                    overlay: Language::create_overlay(edits).into(),
                })?;

        for write in response.writes {
            let (path, text) = write.into_write();

            edits.write(&path, text);
        }

        Ok(())
    }

    /// The names of the files packing gives the packages; `None` where no package file can be uploaded.
    pub fn name_package_files(&self, packages: &[&Package]) -> Result<Vec<Option<String>>> {
        Ok(self
            .worker
            .call::<package_manager_client::Reman, _, _>(NamePackageFiles {
                package_manager: self.name().to_owned().into(),
                packages: packages
                    .iter()
                    .map(|package| reman::Package::from_package(package))
                    .collect::<Vec<_>>()
                    .into(),
            })?
            .names)
    }

    /// Uploads the packages of `workspace`, in their order, which puts dependencies first; a package with a file
    /// uploads that file. `output` is an absolute folder for the files the commands pack.
    pub fn create_publish_plan(
        &self,
        registry: &str,
        workspace: &Path,
        packages: &[(&Package, Option<PathBuf>)],
        output: &Path,
        uses_token: bool,
        uses_identity: bool,
    ) -> Result<PublishPlan> {
        let response =
            self.worker
                .call::<package_manager_client::Reman, _, _>(CreatePublishPlan {
                    package_manager: self.name().to_owned().into(),
                    registry: registry.to_owned().into(),
                    workspace: workspace.to_slash().into(),
                    packages: packages
                        .iter()
                        .map(|(package, file)| reman::PublishPackage {
                            package: reman::Package::from_package(package),
                            file: file
                                .as_ref()
                                .map(|file| file.to_string_lossy().into_owned()),
                        })
                        .collect::<Vec<_>>()
                        .into(),
                    output: output.to_string_lossy().into_owned().into(),
                    uses_token,
                    uses_identity,
                })?;

        Ok(PublishPlan {
            removals: response.plan.removals.iter().map(PathBuf::from).collect(),
            files: response
                .plan
                .files
                .into_iter()
                .map(|write| (PathBuf::from(write.path), write.text))
                .collect(),
            steps: response
                .plan
                .steps
                .into_iter()
                .map(|step| PublishStep {
                    packages: step.packages,
                    commands: step
                        .commands
                        .into_iter()
                        .map(reman::Command::into_command)
                        .collect(),
                })
                .collect(),
        })
    }

    fn to_slashes(paths: &[PathBuf]) -> Vec<String> {
        paths.iter().map(|path| path.to_slash()).collect()
    }

    fn to_paths(paths: &[String]) -> Vec<PathBuf> {
        paths.iter().map(|path| path.to_native_path()).collect()
    }
}
