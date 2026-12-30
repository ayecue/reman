mod handler;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use duplex_channel::{HandlerThread, NextMessage, Responder, StreamResponder};
use duplex_provider::PendingConnection;
use reman_protocol_provider::vcs_provider::{
    Ancestry, ChangedPaths, CheckAncestors, Failure, FileContents, FileHistorySpan, FileText,
    FindLastCommits, LastCommit, ReadChangedPaths, ReadCheckout, ReadCheckoutResponse,
    ReadFileContents, ReadFileHistory, ReadFiles, ReadIndex, ReadIndexResponse, ReadTags,
    ReadTagsResponse, RemanVcs, ResolveRevisions, ResolveRevisionsResponse, Session, WorkerRouter,
};
use reman_vcs_core::VersionControl;

use self::handler::VcsHandler;
use super::STREAM_ITEM_CAPACITY;
use super::session::SessionFolder;
use super::set::ServiceSet;

pub struct VcsService {
    thread: HandlerThread<VcsHandler>,
    names: Vec<String>,
    folder: SessionFolder,
}

impl VcsService {
    pub fn new(version_controls: Vec<Arc<dyn VersionControl>>) -> std::io::Result<Self> {
        let names = version_controls
            .iter()
            .map(|version_control| version_control.name().to_owned())
            .collect();
        let folder = SessionFolder::default();
        let handler_folder = folder.clone();

        Ok(VcsService {
            // Checkouts aren't `Send`, so the handler is built on its thread.
            thread: HandlerThread::start("version controls", move || VcsHandler {
                version_controls: ServiceSet::new(version_controls),
                folder: handler_folder,
                checkouts: BTreeMap::new(),
            })?,
            names,
            folder,
        })
    }

    pub fn describe(&self) -> Vec<String> {
        self.names.clone()
    }
}

impl WorkerRouter for VcsService {
    fn handle_connect(&self, session: Session, connection: PendingConnection<RemanVcs>) {
        self.folder.set(PathBuf::from(session.folder));
        connection.accept(());
    }

    fn handle_read_checkout(
        &self,
        message: ReadCheckout<'static>,
        responder: Responder<ReadCheckoutResponse, Failure>,
        _next: NextMessage<ReadCheckout<'static>>,
    ) {
        self.thread
            .respond(responder, move |handler| handler.read_checkout(&message));
    }

    fn handle_resolve_revisions(
        &self,
        message: ResolveRevisions<'static>,
        responder: Responder<ResolveRevisionsResponse, Failure>,
        _next: NextMessage<ResolveRevisions<'static>>,
    ) {
        self.thread.respond(responder, move |handler| {
            handler.resolve_revisions(&message)
        });
    }

    fn handle_check_ancestors(
        &self,
        message: CheckAncestors<'static>,
        responder: StreamResponder<(), (), Ancestry, Failure>,
        _next: NextMessage<CheckAncestors<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.check_ancestors(&message, writer)
            });
    }

    fn handle_find_last_commits(
        &self,
        message: FindLastCommits<'static>,
        responder: StreamResponder<(), (), LastCommit, Failure>,
        _next: NextMessage<FindLastCommits<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.find_last_commits(&message, writer)
            });
    }

    fn handle_read_changed_paths(
        &self,
        message: ReadChangedPaths<'static>,
        responder: StreamResponder<(), (), ChangedPaths, Failure>,
        _next: NextMessage<ReadChangedPaths<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_changed_paths(&message, writer)
            });
    }

    fn handle_read_files(
        &self,
        message: ReadFiles<'static>,
        responder: StreamResponder<(), (), FileText, Failure>,
        _next: NextMessage<ReadFiles<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_files(&message, writer)
            });
    }

    fn handle_read_file_contents(
        &self,
        message: ReadFileContents<'static>,
        responder: StreamResponder<(), (), FileContents, Failure>,
        _next: NextMessage<ReadFileContents<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_file_contents(&message, writer)
            });
    }

    fn handle_read_file_history(
        &self,
        message: ReadFileHistory<'static>,
        responder: StreamResponder<(), (), FileHistorySpan, Failure>,
        _next: NextMessage<ReadFileHistory<'static>>,
    ) {
        self.thread
            .stream(responder, STREAM_ITEM_CAPACITY, move |handler, writer| {
                handler.read_file_history(&message, writer)
            });
    }

    fn handle_read_tags(
        &self,
        message: ReadTags<'static>,
        responder: Responder<ReadTagsResponse, Failure>,
        _next: NextMessage<ReadTags<'static>>,
    ) {
        self.thread
            .respond(responder, move |handler| handler.read_tags(&message));
    }

    fn handle_read_index(
        &self,
        message: ReadIndex<'static>,
        responder: Responder<ReadIndexResponse, Failure>,
        _next: NextMessage<ReadIndex<'static>>,
    ) {
        self.thread
            .respond(responder, move |handler| handler.read_index(&message));
    }
}
