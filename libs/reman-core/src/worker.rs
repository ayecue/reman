use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use duplex_channel::{Exchange, OutboundMessage, PendingResponse, ResponseStream};
use duplex_core::Message;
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

    /// Whether the worker has the messages that the kind's protocol added in `minor`.
    pub fn serves_minor(&self, kind: WorkerKind, minor: u16) -> Result<bool> {
        Ok(self
            .manager
            .describe(self.worker)?
            .serves_minor(kind, minor))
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
            + Message<Sender = P, Exchange: Exchange<Handle = PendingResponse<T, P::Failure>>>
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
            + Message<Sender = P, Exchange: Exchange<Handle = PendingResponse<T, P::Failure>>>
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
            + Message<Sender = P, Exchange: Exchange<Handle = ResponseStream<(), (), I, P::Failure>>>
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
            + Message<Sender = P, Exchange: Exchange<Handle = ResponseStream<(), (), I, P::Failure>>>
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
            + Message<Sender = P, Exchange: Exchange<Handle = ResponseStream<(), (), I, P::Failure>>>
            + Send
            + 'static,
        I: Clone + Send + 'static,
    {
        self.manager
            .collect_stream_reusable::<P, M, I>(self.worker, message)
    }
}
