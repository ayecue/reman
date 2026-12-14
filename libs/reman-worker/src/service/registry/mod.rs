mod handler;

use std::sync::Arc;

use duplex_core::{NextMessage, PendingConnection, Responder, StreamResponder};
use duplex_driver_process::HandlerThread;
use reman_pm_core::Registry;
use reman_protocol_provider::registry_provider::{
    self, ClassifyUploadFailure, ClassifyUploadFailureResponse, Failure, LookUpProgress,
    LookUpVersions, RemanRegistry, Session, WorkerRouter,
};
use reman_schema::reman::RegistryDescription;

use self::handler::RegistryHandler;
use super::super::client::RemanClient;
use super::STREAM_ITEM_CAPACITY;
use super::set::ServiceSet;

pub struct RegistryService {
    thread: HandlerThread<RegistryHandler>,
    descriptions: Vec<RegistryDescription>,
}

impl RegistryService {
    pub fn new(
        registries: Vec<Arc<dyn Registry>>,
        reman: RemanClient<registry_provider::Worker>,
    ) -> std::io::Result<Self> {
        let descriptions = registries
            .iter()
            .map(|registry| RegistryDescription {
                name: registry.name().to_owned(),
                token_variables: registry
                    .token_variables()
                    .iter()
                    .map(|variable| (*variable).to_owned())
                    .collect(),
                token_origins: registry.token_origins(),
                authorization: registry.authorization().to_owned(),
                identity_variables: registry
                    .identity_variables()
                    .iter()
                    .map(|variable| (*variable).to_owned())
                    .collect(),
            })
            .collect();
        let handler = RegistryHandler {
            registries: ServiceSet::new(registries),
            reman,
        };

        Ok(RegistryService {
            thread: HandlerThread::start("registries", move || handler)?,
            descriptions,
        })
    }

    pub fn describe(&self) -> Vec<RegistryDescription> {
        self.descriptions.clone()
    }
}

impl WorkerRouter for RegistryService {
    fn handle_connect(&self, _session: Session, connection: PendingConnection<RemanRegistry>) {
        connection.accept(());
    }

    fn handle_look_up_versions(
        &self,
        message: LookUpVersions<'static>,
        responder: StreamResponder<(), (), LookUpProgress, Failure>,
        _next: NextMessage<LookUpVersions<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.look_up_versions(&message, writer)
            });
    }

    fn handle_classify_upload_failure(
        &self,
        message: ClassifyUploadFailure<'static>,
        responder: Responder<ClassifyUploadFailureResponse, Failure>,
        _next: NextMessage<ClassifyUploadFailure<'static>>,
    ) {
        self.thread.respond(responder, move |handler| {
            handler.classify_upload_failure(&message)
        });
    }
}
