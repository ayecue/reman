use std::any::Any;
use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, anyhow, bail};
use duplex_channel::{Exchange, OutboundMessage, PendingResponse, ResponseStream};
use duplex_core::Message;
use typecast_binary::Binary;

use super::connection::{InProcessWorker, KindPeer, WorkerConnection, WorkerFailure, WorkerStart};
use super::credential::CredentialSet;
use super::description::WorkerDescription;
use super::kind::WorkerKind;
use super::lock::{LockedWorker, WorkerLock};
use super::store::WorkerStore;

/// Starts each worker once on first use; dropping the manager stops all workers.
pub struct WorkerManager {
    root: PathBuf,
    workers: Vec<ManagedWorker>,
    credentials: CredentialSet,
    responses: Mutex<HashMap<RequestKey, Box<dyn Any + Send>>>,
}

type RequestKey = (usize, &'static str, Vec<u8>);

struct ManagedWorker {
    name: String,
    origin: String,
    source: WorkerSource,
    description: OnceLock<WorkerDescription>,
    connection: Mutex<Option<Result<Arc<WorkerConnection>, String>>>,
}

#[derive(Clone)]
enum WorkerSource {
    Store {
        store: WorkerStore,
        locked_worker: LockedWorker,
        environment: Vec<(OsString, OsString)>,
    },
    InProcess(InProcessWorker),
}

impl WorkerManager {
    /// Token variables excluded from worker environments.
    /// `ACTIONS_ID_TOKEN_REQUEST_TOKEN` requests the CI identity used by npm trusted publishing.
    pub const KNOWN_TOKEN_VARIABLES: [&str; 7] = [
        "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
        "CARGO_REGISTRY_TOKEN",
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "NODE_AUTH_TOKEN",
        "NPM_TOKEN",
        "NUGET_API_KEY",
    ];

    /// `environment` excludes known and declared token variables.
    pub fn open(
        root: &Path,
        store: &WorkerStore,
        lock: &WorkerLock,
        environment: Vec<(OsString, OsString)>,
    ) -> Result<Self> {
        let mut workers = Vec::new();

        for (name, locked_worker) in &lock.workers {
            let description = store.read_description(name, locked_worker)?;
            let worker = ManagedWorker {
                name: name.clone(),
                origin: format!("catalog {}", locked_worker.catalog),
                source: WorkerSource::Store {
                    store: store.clone(),
                    locked_worker: locked_worker.clone(),
                    environment: Vec::new(),
                },
                description: OnceLock::new(),
                connection: Mutex::new(None),
            };
            let _ = worker.description.set(description);

            workers.push(worker);
        }

        let credentials = CredentialSet::default();

        for (index, worker) in workers.iter().enumerate() {
            if let Some(description) = worker.description.get() {
                description
                    .declare_credentials(index, &credentials)
                    .with_context(|| format!("the worker {}", worker.name))?;
            }
        }

        let token_variables = workers
            .iter()
            .flat_map(|worker| {
                worker
                    .description
                    .get()
                    .into_iter()
                    .flat_map(WorkerDescription::token_variables)
                    .map(str::to_owned)
            })
            .chain(Self::KNOWN_TOKEN_VARIABLES.map(str::to_owned))
            .collect::<BTreeSet<_>>();
        let environment = Self::remove_tokens(environment, &token_variables);

        for worker in &mut workers {
            if let WorkerSource::Store {
                environment: worker_environment,
                ..
            } = &mut worker.source
            {
                worker_environment.clone_from(&environment);
            }
        }

        Ok(WorkerManager {
            root: root.to_owned(),
            workers,
            credentials,
            responses: Mutex::default(),
        })
    }

    pub fn in_process(root: &Path, workers: Vec<(String, InProcessWorker)>) -> Self {
        WorkerManager {
            root: root.to_owned(),
            workers: workers
                .into_iter()
                .map(|(name, serve)| ManagedWorker {
                    name,
                    origin: "in this process".to_owned(),
                    source: WorkerSource::InProcess(serve),
                    description: OnceLock::new(),
                    connection: Mutex::new(None),
                })
                .collect(),
            credentials: CredentialSet::default(),
            responses: Mutex::default(),
        }
    }

    /// The same workers for another repository root, such as a base revision's files; they start as their own
    /// processes, so the managers share neither connections nor responses.
    pub fn with_root(&self, root: &Path) -> Self {
        WorkerManager {
            root: root.to_owned(),
            workers: self
                .workers
                .iter()
                .map(|worker| ManagedWorker {
                    name: worker.name.clone(),
                    origin: worker.origin.clone(),
                    source: worker.source.clone(),
                    description: worker.description.clone(),
                    connection: Mutex::new(None),
                })
                .collect(),
            credentials: self.credentials.clone(),
            responses: Mutex::default(),
        }
    }

    pub fn remove_tokens(
        environment: Vec<(OsString, OsString)>,
        token_variables: &BTreeSet<String>,
    ) -> Vec<(OsString, OsString)> {
        environment
            .into_iter()
            .filter(|(name, _)| {
                name.to_str()
                    .is_none_or(|name| !token_variables.contains(name))
            })
            .collect()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn count(&self) -> usize {
        self.workers.len()
    }

    pub fn name(&self, worker: usize) -> &str {
        &self.workers[worker].name
    }

    /// Installed workers use their stored description; in-process workers start to describe themselves.
    pub fn describe(&self, worker: usize) -> Result<&WorkerDescription> {
        let managed_worker = &self.workers[worker];

        if let Some(description) = managed_worker.description.get() {
            return Ok(description);
        }

        let description = self.connect(worker)?.description().clone();

        description
            .declare_credentials(worker, &self.credentials)
            .with_context(|| format!("the worker {}", managed_worker.name))?;

        Ok(managed_worker.description.get_or_init(|| description))
    }

    /// The pairs follow worker order.
    pub fn list(&self, kind: WorkerKind) -> Result<Vec<(usize, String)>> {
        let mut names = Vec::new();

        for worker in 0..self.workers.len() {
            for name in self.describe(worker)?.names(kind) {
                names.push((worker, name.to_owned()));
            }
        }

        Ok(names)
    }

    pub fn find(&self, kind: WorkerKind, name: &str) -> Result<usize> {
        let matches = self
            .list(kind)?
            .into_iter()
            .filter(|(_, other)| other == name)
            .map(|(worker, _)| worker)
            .collect::<Vec<_>>();

        match matches.as_slice() {
            [worker] => Ok(*worker),
            [] => bail!(
                "no worker serves the {kind} `{name}`: add a catalog that offers one to [catalogs] of reman.toml, then run `reman workers update` and `reman workers install`"
            ),
            [first, second, ..] => bail!(
                "the workers {} ({}) and {} ({}) both serve the {kind} `{name}`: remove one of their catalogs from [catalogs] of reman.toml",
                self.workers[*first].name,
                self.workers[*first].origin,
                self.workers[*second].name,
                self.workers[*second].origin
            ),
        }
    }

    /// A failed start is cached and fails later calls.
    pub fn connect(&self, worker: usize) -> Result<Arc<WorkerConnection>> {
        let managed_worker = &self.workers[worker];
        let mut connection = managed_worker
            .connection
            .lock()
            .unwrap_or_else(|error| error.into_inner());

        let connection_entry = connection.get_or_insert_with(|| {
            self.start(worker, managed_worker)
                .map(Arc::new)
                .map_err(|error| format!("{error:#}"))
        });

        match connection_entry {
            Ok(connection_entry) => Ok(Arc::clone(connection_entry)),
            Err(error) => Err(anyhow!("{error}")),
        }
    }

    pub fn set_token(
        &self,
        worker: usize,
        kind: WorkerKind,
        name: &str,
        token: &str,
    ) -> Result<()> {
        self.credentials.set_token(worker, kind, name, token)
    }

    fn start(&self, worker: usize, managed_worker: &ManagedWorker) -> Result<WorkerConnection> {
        let start = match &managed_worker.source {
            WorkerSource::Store {
                store,
                locked_worker,
                environment,
            } => WorkerStart::Program {
                path: store.verify(&managed_worker.name, locked_worker)?,
                environment: environment.clone(),
            },
            WorkerSource::InProcess(serve) => WorkerStart::InProcess(Arc::clone(serve)),
        };

        WorkerConnection::start(
            &managed_worker.name,
            &start,
            &self.root,
            worker,
            &self.credentials,
        )
    }

    pub fn call<P, M, T>(&self, worker: usize, message: M) -> Result<T>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange: Exchange<Handle = PendingResponse<T, P::Failure>>>
            + Send
            + 'static,
        T: Send + 'static,
    {
        let connection = self.connect(worker)?;

        connection
            .call::<P, M, T>(message)?
            .map_err(|failure| self.convert_failure(worker, P::KIND, failure))
    }

    pub fn call_stream<P, M, I>(
        &self,
        worker: usize,
        message: M,
        receive: &mut dyn FnMut(I),
    ) -> Result<()>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange: Exchange<Handle = ResponseStream<(), (), I, P::Failure>>>
            + Send
            + 'static,
        I: Send + 'static,
    {
        let connection = self.connect(worker)?;

        connection
            .call_stream::<P, M, I>(message, receive)?
            .map_err(|failure| self.convert_failure(worker, P::KIND, failure))
    }

    /// Reuses an identical earlier response from this run; the response must be stable during the run.
    pub fn collect_stream_reusable<P, M, I>(&self, worker: usize, message: M) -> Result<Vec<I>>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange: Exchange<Handle = ResponseStream<(), (), I, P::Failure>>>
            + Send
            + 'static,
        I: Clone + Send + 'static,
    {
        self.reuse(worker, message, |message| {
            let mut items = Vec::new();

            self.call_stream::<P, M, I>(worker, message, &mut |item| items.push(item))?;

            Ok(items)
        })
    }

    fn convert_failure(
        &self,
        worker: usize,
        kind: WorkerKind,
        failure: WorkerFailure,
    ) -> anyhow::Error {
        match failure {
            WorkerFailure::Error(message) => anyhow!(message),
            WorkerFailure::Unknown(name) => anyhow!(
                "the worker {} serves no {kind} `{name}`",
                self.workers[worker].name,
            ),
        }
    }

    /// Reuses an identical earlier response from this run; the response must be stable during the run.
    pub fn call_reusable<P, M, T>(&self, worker: usize, message: M) -> Result<T>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange: Exchange<Handle = PendingResponse<T, P::Failure>>>
            + Send
            + 'static,
        T: Clone + Send + 'static,
    {
        self.reuse(worker, message, |message| {
            self.call::<P, M, T>(worker, message)
        })
    }

    fn reuse<M: OutboundMessage<Binary>, T: Clone + Send + 'static>(
        &self,
        worker: usize,
        message: M,
        call: impl FnOnce(M) -> Result<T>,
    ) -> Result<T> {
        let key = (
            worker,
            std::any::type_name::<M>(),
            message
                .encode_body()
                .map_err(|error| anyhow!("encoding a request: {error}"))?,
        );
        let responses = || {
            self.responses
                .lock()
                .unwrap_or_else(|error| error.into_inner())
        };

        if let Some(response) = responses()
            .get(&key)
            .and_then(|response| response.downcast_ref::<T>())
        {
            return Ok(response.clone());
        }

        let response = call(message)?;

        responses().insert(key, Box::new(response.clone()));

        Ok(response)
    }

    pub fn is_started(&self, worker: usize) -> bool {
        self.workers[worker]
            .connection
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_some()
    }
}
