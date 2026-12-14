use std::path::Path;

use duplex_core::{Message, OutboundMessage, StreamResponse};
use reman_worker_manager::{
    CredentialSet, KindPeer, WorkerConnection, WorkerDescription, WorkerKind, WorkerStart,
};
use tempfile::TempDir;
use typecast_binary::Binary;

/// Starts a worker binary in a temporary folder as reman does.
pub struct TestWorker {
    pub dir: TempDir,
    pub connection: WorkerConnection,
}

impl TestWorker {
    /// Uses this process's environment.
    pub fn start(name: &str, binary: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();

        Self::start_in(name, binary, dir)
    }

    pub fn start_in(name: &str, binary: &str, dir: TempDir) -> Self {
        let start = WorkerStart::Program {
            path: binary.into(),
            environment: std::env::vars_os().collect(),
        };
        let connection =
            WorkerConnection::start(name, &start, dir.path(), 0, &CredentialSet::default())
                .unwrap();

        TestWorker { dir, connection }
    }

    pub fn collect<P, M, I>(&self, message: M) -> Vec<I>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange = StreamResponse<(), (), I, P::Failure>>
            + Send
            + 'static,
        I: Send + 'static,
    {
        let mut items = Vec::new();

        self.connection
            .call_stream::<P, M, I>(message, &mut |item| items.push(item))
            .unwrap()
            .ok()
            .unwrap();

        items
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn describe(&self) -> WorkerDescription {
        self.connection.description().clone()
    }

    /// Formats each protocol as `<protocol> <major>.<minor>`.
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
}
