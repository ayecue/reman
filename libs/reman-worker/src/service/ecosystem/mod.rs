mod handler;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use duplex_core::{NextMessage, PendingConnection, Responder, StreamResponder};
use duplex_driver_process::HandlerThread;
use reman_es_core::Ecosystem;
use reman_protocol_provider::ecosystem_provider::{
    CheckOptions, CheckOptionsResponse, CreateLockCommand, CreateLockCommandResponse,
    CreateVersionFiles, CreateVersionFilesResponse, Failure, FindWorkspaces, PackageVersionState,
    ReadPackages, ReadVersionStates, RemanEcosystem, Session, WorkerRouter, WorkspacePackages,
    WorkspacePath, WriteVersions, WriteVersionsResponse,
};
use reman_schema::reman::{EcosystemDescription, VersionSource};

use self::handler::EcosystemHandler;
use super::STREAM_ITEM_CAPACITY;
use super::session::SessionFolder;
use super::set::ServiceSet;

pub struct EcosystemService {
    thread: HandlerThread<EcosystemHandler>,
    descriptions: Vec<EcosystemDescription>,
    root: SessionFolder,
}

impl EcosystemService {
    pub fn new(ecosystems: Vec<Arc<dyn Ecosystem>>) -> anyhow::Result<Self> {
        let mut descriptions = Vec::new();

        for ecosystem in &ecosystems {
            descriptions.push(EcosystemDescription {
                name: ecosystem.name().to_owned(),
                prefix: ecosystem.prefix().to_owned(),
                version_source: VersionSource::from_source(ecosystem.version_scheme().source()),
                discovery: ecosystem.discovery().is_some(),
                task_defaults: ecosystem
                    .task_defaults()
                    .and_then(|defaults| defaults.render())
                    .with_context(|| format!("the default tasks of {}", ecosystem.name()))?,
            });
        }

        let root = SessionFolder::default();
        let handler = EcosystemHandler {
            ecosystems: ServiceSet::new(ecosystems),
            root: root.clone(),
        };

        Ok(EcosystemService {
            thread: HandlerThread::start("ecosystems", move || handler)?,
            descriptions,
            root,
        })
    }

    pub fn describe(&self) -> Vec<EcosystemDescription> {
        self.descriptions.clone()
    }
}

impl WorkerRouter for EcosystemService {
    fn handle_connect(&self, session: Session, connection: PendingConnection<RemanEcosystem>) {
        self.root.set(PathBuf::from(session.root));
        connection.accept(());
    }

    fn handle_check_options(
        &self,
        message: CheckOptions<'static>,
        responder: Responder<CheckOptionsResponse, Failure>,
        _next: NextMessage<CheckOptions<'static>>,
    ) {
        self.thread
            .respond(responder, move |handler| handler.check_options(&message));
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

    fn handle_read_version_states(
        &self,
        message: ReadVersionStates<'static>,
        responder: StreamResponder<(), (), PackageVersionState, Failure>,
        _next: NextMessage<ReadVersionStates<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_version_states(message, writer)
            });
    }

    fn handle_write_versions(
        &self,
        message: WriteVersions<'static>,
        responder: Responder<WriteVersionsResponse, Failure>,
        _next: NextMessage<WriteVersions<'static>>,
    ) {
        self.thread
            .respond(responder, move |handler| handler.write_versions(message));
    }

    fn handle_create_lock_command(
        &self,
        message: CreateLockCommand<'static>,
        responder: Responder<CreateLockCommandResponse, Failure>,
        _next: NextMessage<CreateLockCommand<'static>>,
    ) {
        self.thread.respond(responder, move |handler| {
            handler.create_lock_command(&message)
        });
    }

    fn handle_create_version_files(
        &self,
        message: CreateVersionFiles<'static>,
        responder: Responder<CreateVersionFilesResponse, Failure>,
        _next: NextMessage<CreateVersionFiles<'static>>,
    ) {
        self.thread.respond(responder, move |handler| {
            handler.create_version_files(message)
        });
    }
}
