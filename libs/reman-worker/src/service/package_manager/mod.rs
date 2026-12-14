mod handler;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use duplex_core::{Channel, NextMessage, PendingConnection, Responder, StreamResponder};
use duplex_driver_process::HandlerThread;
use duplex_driver_stream::StreamDriver;
use reman_pm_core::PackageManager;
use reman_protocol_provider::package_manager_provider::{
    self, CreatePublishPlan, CreatePublishPlanResponse, CreateUpdateCommands,
    CreateUpdateCommandsResponse, Detect, DetectResponse, Failure, FindWorkspaces, ListLockFiles,
    ListLockFilesResponse, LockFileChanges, LockFilePackages, NamePackageFiles,
    NamePackageFilesResponse, ReadLockChanges, ReadPackages, ReadRegistryPackages,
    RemanPackageManager, Session, WorkerRouter, WorkspacePackages, WorkspacePath,
    WriteLockVersions, WriteLockVersionsResponse,
};
use reman_schema::reman::PackageManagerDescription;

use self::handler::PackageManagerHandler;
use super::STREAM_ITEM_CAPACITY;
use super::session::SessionFolder;
use super::set::ServiceSet;

pub struct PackageManagerService {
    thread: HandlerThread<PackageManagerHandler>,
    channel: Channel<package_manager_provider::Worker, StreamDriver>,
    descriptions: Vec<PackageManagerDescription>,
    root: SessionFolder,
}

impl PackageManagerService {
    pub fn new(
        package_managers: Vec<Arc<dyn PackageManager>>,
        channel: Channel<package_manager_provider::Worker, StreamDriver>,
    ) -> anyhow::Result<Self> {
        let mut descriptions = Vec::new();

        for manager in &package_managers {
            descriptions.push(PackageManagerDescription {
                name: manager.name().to_owned(),
                ecosystem: manager.ecosystem().to_owned(),
                build_folders: manager.build_folders(),
                lock_files: manager.lock_file_handler().is_some(),
                registry: manager.registry().map(str::to_owned),
                task_defaults: manager
                    .task_defaults()
                    .and_then(|defaults| defaults.render())
                    .with_context(|| format!("the default tasks of {}", manager.name()))?,
            });
        }

        let root = SessionFolder::default();
        let handler = PackageManagerHandler {
            package_managers: ServiceSet::new(package_managers),
            root: root.clone(),
        };

        Ok(PackageManagerService {
            thread: HandlerThread::start("package managers", move || handler)?,
            channel,
            descriptions,
            root,
        })
    }

    pub fn describe(&self) -> Vec<PackageManagerDescription> {
        self.descriptions.clone()
    }
}

impl WorkerRouter for PackageManagerService {
    fn handle_connect(&self, session: Session, connection: PendingConnection<RemanPackageManager>) {
        self.root.set(PathBuf::from(session.root));
        connection.accept(());
    }

    fn handle_detect(
        &self,
        message: Detect<'static>,
        responder: Responder<DetectResponse, Failure>,
        _next: NextMessage<Detect<'static>>,
    ) {
        self.thread
            .respond(responder, move |handler| handler.detect(&message));
    }

    fn handle_find_workspaces(
        &self,
        message: FindWorkspaces<'static>,
        responder: StreamResponder<(), (), WorkspacePath, Failure>,
        _next: NextMessage<FindWorkspaces<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.find_workspaces(&message, writer)
            });
    }

    fn handle_read_packages(
        &self,
        message: ReadPackages<'static>,
        responder: StreamResponder<(), (), WorkspacePackages, Failure>,
        _next: NextMessage<ReadPackages<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_packages(&message, writer)
            });
    }

    fn handle_list_lock_files(
        &self,
        message: ListLockFiles<'static>,
        responder: Responder<ListLockFilesResponse, Failure>,
        _next: NextMessage<ListLockFiles<'static>>,
    ) {
        self.thread
            .respond(responder, move |handler| handler.list_lock_files(&message));
    }

    fn handle_read_lock_changes(
        &self,
        message: ReadLockChanges<'static>,
        responder: StreamResponder<(), (), LockFileChanges, Failure>,
        _next: NextMessage<ReadLockChanges<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_lock_changes(&message, writer)
            });
    }

    fn handle_read_registry_packages(
        &self,
        message: ReadRegistryPackages<'static>,
        responder: StreamResponder<(), (), LockFilePackages, Failure>,
        _next: NextMessage<ReadRegistryPackages<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_registry_packages(&message, writer)
            });
    }

    fn handle_create_update_commands(
        &self,
        message: CreateUpdateCommands<'static>,
        responder: Responder<CreateUpdateCommandsResponse, Failure>,
        _next: NextMessage<CreateUpdateCommands<'static>>,
    ) {
        self.thread.respond(responder, move |handler| {
            handler.create_update_commands(&message)
        });
    }

    fn handle_write_lock_versions(
        &self,
        message: WriteLockVersions<'static>,
        responder: Responder<WriteLockVersionsResponse, Failure>,
        _next: NextMessage<WriteLockVersions<'static>>,
    ) {
        self.thread.respond(responder, move |handler| {
            handler.write_lock_versions(message)
        });
    }

    fn handle_name_package_files(
        &self,
        message: NamePackageFiles<'static>,
        responder: Responder<NamePackageFilesResponse, Failure>,
        _next: NextMessage<NamePackageFiles<'static>>,
    ) {
        self.thread.respond(responder, move |handler| {
            handler.name_package_files(message)
        });
    }

    fn handle_create_publish_plan(
        &self,
        message: CreatePublishPlan<'static>,
        responder: Responder<CreatePublishPlanResponse, Failure>,
        _next: NextMessage<CreatePublishPlan<'static>>,
    ) {
        let Some(version) = self.channel.version() else {
            return responder.fail(Failure::Error {
                message: "the channel has no connection".to_owned(),
            });
        };

        self.thread.respond(responder, move |handler| {
            handler.create_publish_plan(message, version.minor)
        });
    }
}
