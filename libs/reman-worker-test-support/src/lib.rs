use std::path::Path;

use anyhow::{Context, Result, anyhow};
use duplex_channel::{Exchange, OutboundMessage, PendingResponse, ResponseStream};
use duplex_core::Message;
use reman_worker_manager::{
    CredentialSet, KindPeer, WorkerConnection, WorkerDescription, WorkerFailure, WorkerKind,
    WorkerStart,
};
use tempfile::TempDir;
use typecast_binary::Binary;

/// A worker binary started as reman starts it, with this process's environment. Dropping it stops the worker.
pub struct TestWorker {
    connection: WorkerConnection,
    dir: TempDir,
}

impl TestWorker {
    pub fn start(name: &str, binary: impl AsRef<Path>) -> Result<Self> {
        Self::start_in(
            name,
            binary,
            tempfile::tempdir().context("creating a temporary folder")?,
        )
    }

    /// The test prepares `dir` before the worker starts.
    pub fn start_in(name: &str, binary: impl AsRef<Path>, dir: TempDir) -> Result<Self> {
        let start = WorkerStart::Program {
            path: binary.as_ref().to_owned(),
            environment: std::env::vars_os().collect(),
        };
        let connection =
            WorkerConnection::start(name, &start, dir.path(), 0, &CredentialSet::default())?;

        Ok(TestWorker { connection, dir })
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn connection(&self) -> &WorkerConnection {
        &self.connection
    }

    /// Worker failures become `anyhow::Error`.
    pub fn call<P, M, T>(&self, message: M) -> Result<T>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange: Exchange<Handle = PendingResponse<T, P::Failure>>>
            + Send
            + 'static,
        T: Send + 'static,
    {
        self.connection
            .call::<P, M, T>(message)?
            .map_err(Self::describe_failure)
    }

    /// Worker failures become `anyhow::Error`.
    pub fn collect<P, M, I>(&self, message: M) -> Result<Vec<I>>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange: Exchange<Handle = ResponseStream<(), (), I, P::Failure>>>
            + Send
            + 'static,
        I: Send + 'static,
    {
        let mut items = Vec::new();

        self.connection
            .call_stream::<P, M, I>(message, &mut |item| items.push(item))?
            .map_err(Self::describe_failure)?;

        Ok(items)
    }

    pub fn describe(&self) -> &WorkerDescription {
        self.connection.description()
    }

    /// Each protocol as `<protocol> <major>.<minor>`.
    pub fn list_protocols(&self) -> Vec<String> {
        self.describe()
            .protocols
            .iter()
            .map(|(name, version)| format!("{name} {version}"))
            .collect()
    }

    pub fn list_names(&self) -> Vec<(WorkerKind, Vec<String>)> {
        let description = self.describe();

        description
            .kinds()
            .into_iter()
            .map(|kind| {
                (
                    kind,
                    description
                        .names(kind)
                        .into_iter()
                        .map(str::to_owned)
                        .collect::<Vec<_>>(),
                )
            })
            .collect()
    }

    fn describe_failure(failure: WorkerFailure) -> anyhow::Error {
        match failure {
            WorkerFailure::Error(message) => {
                anyhow!("the worker responded with an error: {message}")
            }
            WorkerFailure::Unknown(name) => anyhow!("the worker serves nothing named {name}"),
        }
    }
}
