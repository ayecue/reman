use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use duplex_core::{NextMessage, Responder};
use reman_es_core::{Ecosystem, FileTree, PackageDiscovery, PathExt, SlashPath};
use reman_pm_core::{LockFileHandler, PackageManager};
use reman_worker_protocol::VersionChangeRecord;
use reman_worker_protocol::provider::{
    CheckOptions, CreateLockCommand, CreateUpdateCommand, CreateVersionFile, Describe, Detect,
    Discovery, EcosystemDescription, FileWrite, FindWorkspaces, ListLockFiles, LockChange, Package,
    PackageManagerDescription, ReadLockChanges, ReadPackages, ReadRegistryPackages,
    ReadVersionStates, RegistryPackage, VersionChange, VersionSource, VersionState,
    WorkerDescription, WorkerFailure, WorkerRouter, WriteLockVersions, WriteVersions,
};

use super::Worker;
use super::editor::WorkerEditor;

pub struct WorkerService {
    worker: Worker,
    state: RefCell<ServiceState>,
}

#[derive(Default)]
struct ServiceState {
    root: Option<PathBuf>,
    overlay: BTreeMap<PathBuf, String>,
}

type Outcome<T> = Result<T, WorkerFailure>;

impl WorkerService {
    pub fn new(worker: Worker) -> Self {
        WorkerService {
            worker,
            state: RefCell::new(ServiceState::default()),
        }
    }

    fn finish<T>(responder: Responder<T, WorkerFailure>, outcome: Outcome<T>) {
        match outcome {
            Ok(value) => responder.respond(value),
            Err(failure) => responder.fail(failure),
        }
    }

    fn fail(error: &anyhow::Error) -> WorkerFailure {
        WorkerFailure::Failure {
            message: format!("{error:#}"),
        }
    }

    fn root(&self) -> Outcome<PathBuf> {
        self.state
            .borrow()
            .root
            .clone()
            .ok_or_else(|| WorkerFailure::Failure {
                message: "`Describe` names the repository first".to_owned(),
            })
    }

    fn find_ecosystem(&self, name: &str) -> Outcome<&Arc<dyn Ecosystem>> {
        self.worker
            .ecosystems
            .iter()
            .find(|ecosystem| ecosystem.name() == name)
            .ok_or_else(|| WorkerFailure::Unknown {
                name: name.to_owned(),
            })
    }

    fn find_package_manager(&self, name: &str) -> Outcome<&Arc<dyn PackageManager>> {
        self.worker
            .package_managers
            .iter()
            .find(|manager| manager.name() == name)
            .ok_or_else(|| WorkerFailure::Unknown {
                name: name.to_owned(),
            })
    }

    fn find_lock_file_handler(&self, name: &str) -> Outcome<&dyn LockFileHandler> {
        self.find_package_manager(name)?
            .lock_file_handler()
            .ok_or_else(|| WorkerFailure::Failure {
                message: format!("{name} has no lock files"),
            })
    }

    fn find_discovery(&self, discovery: &Discovery) -> Outcome<&dyn PackageDiscovery> {
        match discovery {
            Discovery::Ecosystem { name } => {
                self.find_ecosystem(name)?
                    .discovery()
                    .ok_or_else(|| WorkerFailure::Failure {
                        message: format!("{name} finds no packages of its own"),
                    })
            }
            Discovery::PackageManager { name } => {
                Ok(&**self.find_package_manager(name)? as &dyn PackageDiscovery)
            }
        }
    }

    fn describe(&self, root: &str) -> Outcome<WorkerDescription> {
        self.state.borrow_mut().root = Some(PathBuf::from(root));

        let mut ecosystems = Vec::new();
        let mut package_managers = Vec::new();

        for ecosystem in &self.worker.ecosystems {
            ecosystems.push(EcosystemDescription {
                name: ecosystem.name().to_owned(),
                prefix: ecosystem.prefix().to_owned(),
                version_source: VersionSource::from_source(ecosystem.version_scheme().source()),
                discovery: ecosystem.discovery().is_some(),
                task_defaults: ecosystem
                    .task_defaults()
                    .and_then(|defaults| defaults.render())
                    .map_err(|error| Self::fail(&error))?,
            });
        }

        for manager in &self.worker.package_managers {
            package_managers.push(PackageManagerDescription {
                name: manager.name().to_owned(),
                ecosystem: manager.ecosystem().to_owned(),
                build_folders: manager.build_folders(),
                lock_files: manager.lock_file_handler().is_some(),
                task_defaults: manager
                    .task_defaults()
                    .and_then(|defaults| defaults.render())
                    .map_err(|error| Self::fail(&error))?,
            });
        }

        Ok(WorkerDescription {
            ecosystems,
            package_managers,
        })
    }

    fn find_workspaces(&self, message: &FindWorkspaces<'_>) -> Outcome<Vec<String>> {
        let root = self.root()?;
        let folders = &message.build_folders;
        let files = message
            .files
            .iter()
            .map(|file| file.to_native_path())
            .collect::<Vec<_>>();

        Ok(self
            .find_discovery(&message.discovery)?
            .find_workspaces(&FileTree::new(&root, folders), &files)
            .map_err(|error| Self::fail(&error))?
            .iter()
            .map(|folder| folder.to_slash())
            .collect())
    }

    fn read_packages(&self, message: &ReadPackages<'_>) -> Outcome<Vec<Package>> {
        let root = self.root()?;
        let folders = &message.build_folders;
        let packages = self
            .find_discovery(&message.discovery)?
            .packages(
                &FileTree::new(&root, folders),
                &message.workspace.to_native_path(),
            )
            .map_err(|error| Self::fail(&error))?;

        Ok(packages.iter().map(Package::from_package).collect())
    }

    fn read_version_states(&self, message: ReadVersionStates<'_>) -> Outcome<Vec<VersionState>> {
        let root = self.root()?;
        let scheme = self.find_ecosystem(&message.ecosystem)?.version_scheme();
        let mut states = Vec::new();

        for package in message.packages.into_owned() {
            let package = package.into_package();
            let state = scheme
                .has_open_version(&root, &package)
                .and_then(|open| {
                    Ok(VersionState {
                        open,
                        imports: scheme.read_imports(&root, &package)?,
                    })
                })
                .map_err(|error| Self::fail(&error))?;

            states.push(state);
        }

        Ok(states)
    }

    fn write_changes(
        &self,
        build_folders: &[String],
        changes: Vec<VersionChange>,
        write: impl Fn(&[reman_es_core::VersionChange<'_>], &mut WorkerEditor<'_>) -> anyhow::Result<()>,
    ) -> Outcome<Vec<FileWrite>> {
        let root = self.root()?;
        let mut state = self.state.borrow_mut();
        let mut editor = WorkerEditor {
            root: &root,
            build_folders,
            overlay: &mut state.overlay,
            writes: Vec::new(),
        };

        let records = changes
            .into_iter()
            .map(VersionChange::into_record)
            .collect::<Vec<_>>();
        let changes = records
            .iter()
            .map(VersionChangeRecord::as_change)
            .collect::<Vec<_>>();

        write(&changes, &mut editor).map_err(|error| Self::fail(&error))?;

        Ok(editor
            .writes
            .into_iter()
            .map(|(path, text)| FileWrite {
                path: path.to_slash(),
                text,
            })
            .collect())
    }

    fn parse_options(text: &str) -> Outcome<toml::Table> {
        toml::from_str(text).map_err(|error| WorkerFailure::Failure {
            message: format!("the options aren't TOML: {error}"),
        })
    }
}

impl WorkerRouter for WorkerService {
    fn handle_describe(
        &self,
        message: Describe<'static>,
        responder: Responder<WorkerDescription, WorkerFailure>,
        _next: NextMessage<Describe<'static>>,
    ) {
        Self::finish(responder, self.describe(&message.root));
    }

    fn handle_find_workspaces(
        &self,
        message: FindWorkspaces<'static>,
        responder: Responder<Vec<String>, WorkerFailure>,
        _next: NextMessage<FindWorkspaces<'static>>,
    ) {
        Self::finish(responder, self.find_workspaces(&message));
    }

    fn handle_read_packages(
        &self,
        message: ReadPackages<'static>,
        responder: Responder<Vec<Package>, WorkerFailure>,
        _next: NextMessage<ReadPackages<'static>>,
    ) {
        Self::finish(responder, self.read_packages(&message));
    }

    fn handle_read_version_states(
        &self,
        message: ReadVersionStates<'static>,
        responder: Responder<Vec<VersionState>, WorkerFailure>,
        _next: NextMessage<ReadVersionStates<'static>>,
    ) {
        Self::finish(responder, self.read_version_states(message));
    }

    fn handle_write_versions(
        &self,
        message: WriteVersions<'static>,
        responder: Responder<Vec<FileWrite>, WorkerFailure>,
        _next: NextMessage<WriteVersions<'static>>,
    ) {
        let outcome = self
            .find_ecosystem(&message.ecosystem)
            .map(Arc::clone)
            .and_then(|ecosystem| {
                self.write_changes(
                    &message.build_folders,
                    message.changes.into_owned(),
                    |changes, editor| ecosystem.version_scheme().write_versions(changes, editor),
                )
            });

        Self::finish(responder, outcome);
    }

    fn handle_check_options(
        &self,
        message: CheckOptions<'static>,
        responder: Responder<Option<String>>,
        _next: NextMessage<CheckOptions<'static>>,
    ) {
        let problem = match (
            self.find_ecosystem(&message.ecosystem),
            Self::parse_options(&message.options.text),
        ) {
            (Ok(ecosystem), Ok(options)) => ecosystem
                .check_options(&options)
                .err()
                .map(|error| format!("{error:#}")),
            (Err(_), _) => Some(format!("the worker serves no {}", message.ecosystem)),
            (
                _,
                Err(WorkerFailure::Failure { message } | WorkerFailure::Unknown { name: message }),
            ) => Some(message),
        };

        responder.respond(problem);
    }

    fn handle_create_lock_command(
        &self,
        message: CreateLockCommand<'static>,
        responder: Responder<String, WorkerFailure>,
        _next: NextMessage<CreateLockCommand<'static>>,
    ) {
        let outcome = self
            .find_ecosystem(&message.ecosystem)
            .and_then(|ecosystem| {
                ecosystem
                    .version_scheme()
                    .lock_command(
                        &Self::parse_options(&message.options.text)?,
                        &message.folders,
                    )
                    .map_err(|error| Self::fail(&error))
            });

        Self::finish(responder, outcome);
    }

    fn handle_create_version_file(
        &self,
        message: CreateVersionFile<'static>,
        responder: Responder<Option<FileWrite>, WorkerFailure>,
        _next: NextMessage<CreateVersionFile<'static>>,
    ) {
        let outcome = self.root().and_then(|root| {
            Ok(self
                .find_ecosystem(&message.ecosystem)?
                .version_scheme()
                .version_file(&root, &message.package.into_package())
                .map_err(|error| Self::fail(&error))?
                .map(|(path, text)| FileWrite {
                    path: path.to_slash(),
                    text,
                }))
        });

        Self::finish(responder, outcome);
    }

    fn handle_detect(
        &self,
        message: Detect<'static>,
        responder: Responder<bool, WorkerFailure>,
        _next: NextMessage<Detect<'static>>,
    ) {
        let outcome = self.root().and_then(|root| {
            self.find_package_manager(&message.package_manager)?
                .detect(&root, &message.workspace.to_native_path())
                .map_err(|error| Self::fail(&error))
        });

        Self::finish(responder, outcome);
    }

    fn handle_list_lock_files(
        &self,
        message: ListLockFiles<'static>,
        responder: Responder<Vec<String>, WorkerFailure>,
        _next: NextMessage<ListLockFiles<'static>>,
    ) {
        let outcome = self
            .find_lock_file_handler(&message.package_manager)
            .and_then(|handler| {
                Ok(handler
                    .lock_files(&message.workspace.to_native_path())
                    .map_err(|error| Self::fail(&error))?
                    .iter()
                    .map(|path| path.to_slash())
                    .collect())
            });

        Self::finish(responder, outcome);
    }

    fn handle_read_lock_changes(
        &self,
        message: ReadLockChanges<'static>,
        responder: Responder<Vec<LockChange>, WorkerFailure>,
        _next: NextMessage<ReadLockChanges<'static>>,
    ) {
        let outcome = self
            .find_lock_file_handler(&message.package_manager)
            .and_then(|handler| {
                handler
                    .lock_changes(
                        &message.lock.to_native_path(),
                        &message.before,
                        &message.after,
                    )
                    .map_err(|error| Self::fail(&error))
            })
            .map(|changes| changes.iter().map(LockChange::from_change).collect());

        Self::finish(responder, outcome);
    }

    fn handle_read_registry_packages(
        &self,
        message: ReadRegistryPackages<'static>,
        responder: Responder<Vec<RegistryPackage>, WorkerFailure>,
        _next: NextMessage<ReadRegistryPackages<'static>>,
    ) {
        let outcome = self
            .find_lock_file_handler(&message.package_manager)
            .and_then(|handler| {
                handler
                    .parse_registry_packages(&message.text)
                    .map_err(|error| Self::fail(&error))
            })
            .map(|packages| packages.iter().map(RegistryPackage::from_package).collect());

        Self::finish(responder, outcome);
    }

    fn handle_create_update_command(
        &self,
        message: CreateUpdateCommand<'static>,
        responder: Responder<Option<Vec<String>>, WorkerFailure>,
        _next: NextMessage<CreateUpdateCommand<'static>>,
    ) {
        let packages = message
            .packages
            .iter()
            .map(|package| (package.name.as_str(), package.version.clone()))
            .collect::<Vec<_>>();
        let outcome = self
            .find_lock_file_handler(&message.package_manager)
            .and_then(|handler| {
                handler
                    .update_command(&message.lock, &packages, message.depth as usize)
                    .map_err(|error| Self::fail(&error))
            });

        Self::finish(responder, outcome);
    }

    fn handle_write_lock_versions(
        &self,
        message: WriteLockVersions<'static>,
        responder: Responder<Vec<FileWrite>, WorkerFailure>,
        _next: NextMessage<WriteLockVersions<'static>>,
    ) {
        let outcome = self
            .find_lock_file_handler(&message.package_manager)
            .and_then(|handler| {
                self.write_changes(
                    &message.build_folders,
                    message.changes.into_owned(),
                    |changes, editor| handler.write_versions(changes, editor),
                )
            });

        Self::finish(responder, outcome);
    }
}
