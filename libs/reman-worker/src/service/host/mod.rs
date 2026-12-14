mod handler;

use std::sync::Arc;

use duplex_core::{NextMessage, Responder, StreamResponder};
use duplex_driver_process::HandlerThread;
use reman_host_core::Host;
use reman_protocol_provider::host_provider::{
    self, CreateReleases, CreateReleasesProgress, CreateTags, CreateTagsProgress, Failure,
    FindRepository, FindRepositoryResponse, ReadReleases, ReadReleasesProgress, UploadAssets,
    UploadAssetsProgress, WorkerRouter,
};
use reman_schema::reman::HostDescription;

use self::handler::HostHandler;
use super::super::client::RemanClient;
use super::STREAM_ITEM_CAPACITY;
use super::set::ServiceSet;

pub struct HostService {
    thread: HandlerThread<HostHandler>,
    descriptions: Vec<HostDescription>,
}

impl HostService {
    pub fn new(
        hosts: Vec<Arc<dyn Host>>,
        reman: RemanClient<host_provider::Worker>,
    ) -> std::io::Result<Self> {
        let descriptions = hosts
            .iter()
            .map(|host| HostDescription {
                name: host.name().to_owned(),
                token_variables: host
                    .token_variables()
                    .iter()
                    .map(|variable| (*variable).to_owned())
                    .collect(),
                token_origins: host.token_origins(),
                authorization: host.authorization().to_owned(),
            })
            .collect();
        let handler = HostHandler {
            hosts: ServiceSet::new(hosts),
            reman,
        };

        Ok(HostService {
            thread: HandlerThread::start("hosts", move || handler)?,
            descriptions,
        })
    }

    pub fn describe(&self) -> Vec<HostDescription> {
        self.descriptions.clone()
    }
}

impl WorkerRouter for HostService {
    fn handle_find_repository(
        &self,
        message: FindRepository<'static>,
        responder: Responder<FindRepositoryResponse, Failure>,
        _next: NextMessage<FindRepository<'static>>,
    ) {
        self.thread
            .respond(responder, move |handler| handler.find_repository(&message));
    }

    fn handle_read_releases(
        &self,
        message: ReadReleases<'static>,
        responder: StreamResponder<(), (), ReadReleasesProgress, Failure>,
        _next: NextMessage<ReadReleases<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_releases(&message, writer)
            });
    }

    fn handle_create_tags(
        &self,
        message: CreateTags<'static>,
        responder: StreamResponder<(), (), CreateTagsProgress, Failure>,
        _next: NextMessage<CreateTags<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.create_tags(&message, writer)
            });
    }

    fn handle_create_releases(
        &self,
        message: CreateReleases<'static>,
        responder: StreamResponder<(), (), CreateReleasesProgress, Failure>,
        _next: NextMessage<CreateReleases<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.create_releases(&message, writer)
            });
    }

    fn handle_upload_assets(
        &self,
        message: UploadAssets<'static>,
        responder: StreamResponder<(), (), UploadAssetsProgress, Failure>,
        _next: NextMessage<UploadAssets<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.upload_assets(&message, writer)
            });
    }
}
