use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use duplex_core::{Message, OutboundMessage, StreamResponse, ValueResponse};
use reman_http::RetryNotice;
use reman_worker_manager::{KindPeer, WorkerKind, WorkerManager};
use typecast_binary::Binary;

#[derive(Clone)]
pub struct WorkerHandle {
    manager: Arc<WorkerManager>,
    worker: usize,
}

impl WorkerHandle {
    pub fn new(manager: Arc<WorkerManager>, worker: usize) -> Self {
        WorkerHandle { manager, worker }
    }

    pub fn name(&self) -> &str {
        self.manager.name(self.worker)
    }

    pub fn log_wait(&self, until_unix_ms: u64, reason: String) {
        let notice = RetryNotice::Wait {
            until: SystemTime::UNIX_EPOCH + Duration::from_millis(until_unix_ms),
            reason,
        };

        eprintln!("note: the worker {}: {}", self.name(), notice.describe());
    }

    pub fn set_token(&self, kind: WorkerKind, name: &str, token: &str) -> Result<()> {
        self.manager.set_token(self.worker, kind, name, token)
    }

    /// Responses are cached for one run.
    pub fn call_reusable<P, M, T>(&self, message: M) -> Result<T>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange = ValueResponse<T, P::Failure>>
            + Send
            + 'static,
        T: Clone + Send + 'static,
    {
        self.manager.call_reusable::<P, M, T>(self.worker, message)
    }

    pub fn call<P, M, T>(&self, message: M) -> Result<T>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange = ValueResponse<T, P::Failure>>
            + Send
            + 'static,
        T: Send + 'static,
    {
        self.manager.call::<P, M, T>(self.worker, message)
    }

    pub fn call_stream<P, M, I>(&self, message: M, receive: &mut dyn FnMut(I)) -> Result<()>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange = StreamResponse<(), (), I, P::Failure>>
            + Send
            + 'static,
        I: Send + 'static,
    {
        self.manager
            .call_stream::<P, M, I>(self.worker, message, receive)
    }

    pub fn collect_stream<P, M, I>(&self, message: M) -> Result<Vec<I>>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange = StreamResponse<(), (), I, P::Failure>>
            + Send
            + 'static,
        I: Send + 'static,
    {
        let mut stream_items = Vec::new();

        self.call_stream::<P, M, I>(message, &mut |stream_item| {
            stream_items.push(stream_item);
        })?;

        Ok(stream_items)
    }

    /// Stream items are cached for one run.
    pub fn collect_stream_reusable<P, M, I>(&self, message: M) -> Result<Vec<I>>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange = StreamResponse<(), (), I, P::Failure>>
            + Send
            + 'static,
        I: Clone + Send + 'static,
    {
        self.manager
            .collect_stream_reusable::<P, M, I>(self.worker, message)
    }
}
