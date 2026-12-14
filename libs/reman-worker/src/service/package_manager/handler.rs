use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow};
use duplex_driver_process::ResponseWriter;
use reman_es_core::{PathExt, SlashPath};
use reman_pm_core::{
    LockFileHandler, PackageManager, PublishAuthentication, PublishPackage, PublishRequest,
};
use reman_protocol_provider::package_manager_provider::{
    CreatePublishPlan, CreatePublishPlanResponse, CreateUpdateCommands,
    CreateUpdateCommandsResponse, Detect, DetectResponse, Failure, FindWorkspaces, ListLockFiles,
    ListLockFilesResponse, LockFileChanges, LockFilePackages, NamePackageFiles,
    NamePackageFilesResponse, ReadLockChanges, ReadPackages, ReadRegistryPackages,
    WorkspacePackages, WorkspacePath, WriteLockVersions, WriteLockVersionsResponse,
};
use reman_schema::reman::{
    Command, FileWrite, LockChange, PublishPlan, PublishStep, RegistryPackage,
};

use super::super::discovery::DiscoveryCall;
use super::super::overlay_editor::OverlayEditor;
use super::super::session::SessionFolder;
use super::super::set::ServiceSet;

pub(super) struct PackageManagerHandler {
    pub(super) package_managers: ServiceSet<dyn PackageManager>,
    pub(super) root: SessionFolder,
}

type Outcome<T> = Result<T, Failure>;

impl PackageManagerHandler {
    /// The `reman-package-manager` minor whose `CreatePublishPlan` carries `uses_token` and `uses_identity`.
    const AUTHENTICATION_MINOR: u16 = 1;

    pub(super) fn find_lock_file_handler(&self, name: &str) -> Outcome<&dyn LockFileHandler> {
        Ok(self
            .package_managers
            .find(name)?
            .lock_file_handler()
            .ok_or_else(|| anyhow!("{name} has no lock files"))?)
    }

    pub(super) fn detect(&self, message: &Detect<'_>) -> Outcome<DetectResponse> {
        let root = self.root.read()?;
        let manager = self.package_managers.find(&message.package_manager)?;
        let detections = message
            .workspaces
            .iter()
            .map(|workspace| {
                manager
                    .detect(root, &workspace.to_native_path())
                    .with_context(|| {
                        format!(
                            "detecting {} in {}",
                            manager.name(),
                            workspace.to_native_path().describe_folder()
                        )
                    })
                    .map_err(Failure::from)
            })
            .collect::<Outcome<_>>()?;

        Ok(DetectResponse { detections })
    }

    pub(super) fn find_workspaces(
        &self,
        message: &FindWorkspaces<'_>,
        writer: &ResponseWriter<WorkspacePath>,
    ) -> Outcome<()> {
        let root = self.root.read()?;
        let call = DiscoveryCall {
            discovery: &**self.package_managers.find(&message.package_manager)?,
            root,
            build_folders: &message.build_folders,
        };

        for path in call.find_workspaces(&message.files)? {
            writer.send(WorkspacePath { path })?;
        }

        Ok(())
    }

    pub(super) fn read_packages(
        &self,
        message: &ReadPackages<'_>,
        writer: &ResponseWriter<WorkspacePackages>,
    ) -> Outcome<()> {
        let root = self.root.read()?;
        let call = DiscoveryCall {
            discovery: &**self.package_managers.find(&message.package_manager)?,
            root,
            build_folders: &message.build_folders,
        };

        for workspace in message.workspaces.iter() {
            writer.send(WorkspacePackages {
                workspace: call.read_workspace(workspace)?,
            })?;
        }

        Ok(())
    }

    pub(super) fn list_lock_files(
        &self,
        message: &ListLockFiles<'_>,
    ) -> Outcome<ListLockFilesResponse> {
        let handler = self.find_lock_file_handler(&message.package_manager)?;
        let locks = message
            .workspaces
            .iter()
            .map(|workspace| {
                let locks = handler.lock_files(&workspace.to_native_path())?;

                Ok(locks.iter().map(|lock| lock.to_slash()).collect())
            })
            .collect::<Outcome<_>>()?;

        Ok(ListLockFilesResponse { locks })
    }

    pub(super) fn read_lock_changes(
        &self,
        message: &ReadLockChanges<'_>,
        writer: &ResponseWriter<LockFileChanges>,
    ) -> Outcome<()> {
        let handler = self.find_lock_file_handler(&message.package_manager)?;

        for lock in message.locks.iter() {
            let changes = handler
                .lock_changes(&lock.path.to_native_path(), &lock.before, &lock.after)
                .with_context(|| format!("comparing {}", lock.path))?;

            writer.send(LockFileChanges {
                changes: changes
                    .into_iter()
                    .map(|change| match change {
                        reman_pm_core::LockChange::Folder(path) => LockChange::Folder {
                            path: path.to_slash(),
                        },
                        reman_pm_core::LockChange::Package(name) => LockChange::Package { name },
                    })
                    .collect(),
            })?;
        }

        Ok(())
    }

    pub(super) fn read_registry_packages(
        &self,
        message: &ReadRegistryPackages<'_>,
        writer: &ResponseWriter<LockFilePackages>,
    ) -> Outcome<()> {
        let root = self.root.read()?;
        let handler = self.find_lock_file_handler(&message.package_manager)?;

        for lock in message.locks.iter() {
            let packages = std::fs::read_to_string(root.join(lock.to_native_path()))
                .with_context(|| format!("reading {lock}"))
                .and_then(|text| handler.parse_registry_packages(&text))
                .with_context(|| format!("parsing {lock}"))?;

            writer.send(LockFilePackages {
                packages: packages
                    .into_iter()
                    .map(|package| RegistryPackage {
                        name: package.name,
                        version: package.version.to_string(),
                    })
                    .collect(),
            })?;
        }

        Ok(())
    }

    pub(super) fn create_update_commands(
        &self,
        message: &CreateUpdateCommands<'_>,
    ) -> Outcome<CreateUpdateCommandsResponse> {
        let root = self.root.read()?;
        let handler = self.find_lock_file_handler(&message.package_manager)?;
        let commands = message
            .updates
            .iter()
            .map(|update| {
                let lock = update.lock.to_native_path();
                let packages = update
                    .packages
                    .iter()
                    .map(|package| (package.name.as_str(), package.version.clone()))
                    .collect::<Vec<_>>();
                let arguments = std::fs::read_to_string(root.join(&lock))
                    .with_context(|| format!("reading {}", update.lock))
                    .and_then(|text| {
                        handler.update_command(&text, &packages, update.depth as usize)
                    })?;
                let Some([program, arguments @ ..]) = arguments.as_deref() else {
                    return Ok(None);
                };
                let folder = lock.parent().unwrap_or(Path::new("")).to_owned();

                Ok(Some(Command::from_command(
                    reman_es_core::Command::new(program, folder).arguments(arguments),
                )))
            })
            .collect::<Outcome<_>>()?;

        Ok(CreateUpdateCommandsResponse { commands })
    }

    pub(super) fn write_lock_versions(
        &self,
        message: WriteLockVersions<'_>,
    ) -> Outcome<WriteLockVersionsResponse> {
        let root = self.root.read()?;
        let handler = self.find_lock_file_handler(&message.package_manager)?;
        let writes = OverlayEditor::new(root, &message.build_folders, &message.overlay)
            .write_changes(message.changes.into_owned(), |changes, editor| {
                handler.write_versions(changes, editor)
            })?;

        Ok(WriteLockVersionsResponse { writes })
    }

    pub(super) fn name_package_files(
        &self,
        message: NamePackageFiles<'_>,
    ) -> Outcome<NamePackageFilesResponse> {
        let manager = self.package_managers.find(&message.package_manager)?;

        Ok(NamePackageFilesResponse {
            names: message
                .packages
                .into_owned()
                .into_iter()
                .map(|package| manager.package_file_name(&package.into_package()))
                .collect(),
        })
    }

    pub(super) fn create_publish_plan(
        &self,
        message: CreatePublishPlan<'_>,
        protocol_minor: u16,
    ) -> Outcome<CreatePublishPlanResponse> {
        let root = self.root.read()?;
        let manager = self.package_managers.find(&message.package_manager)?;
        let packages = message
            .packages
            .iter()
            .map(|publish| publish.package.clone().into_package())
            .collect::<Vec<_>>();
        let workspace = message.workspace.to_native_path();
        let request = PublishRequest {
            root,
            registry: &message.registry,
            workspace: &workspace,
            packages: packages
                .iter()
                .zip(message.packages.iter())
                .map(|(package, publish)| PublishPackage {
                    package,
                    file: publish.file.as_deref().map(PathBuf::from),
                })
                .collect(),
            output: Path::new(&*message.output),
            authentication: (protocol_minor >= Self::AUTHENTICATION_MINOR).then_some(
                PublishAuthentication {
                    uses_token: message.uses_token,
                    uses_identity: message.uses_identity,
                },
            ),
        };
        let plan = manager.publish_plan(&request)?;

        Ok(CreatePublishPlanResponse {
            plan: PublishPlan {
                removals: plan
                    .removals
                    .iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect(),
                files: plan
                    .files
                    .into_iter()
                    .map(|(path, text)| FileWrite {
                        path: path.to_string_lossy().into_owned(),
                        text,
                    })
                    .collect(),
                steps: plan
                    .steps
                    .into_iter()
                    .map(|step| PublishStep {
                        packages: step.packages,
                        commands: step
                            .commands
                            .into_iter()
                            .map(Command::from_command)
                            .collect(),
                    })
                    .collect(),
            },
        })
    }
}
