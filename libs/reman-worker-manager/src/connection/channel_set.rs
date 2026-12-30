use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use duplex_channel::ChannelOptions;
use duplex_client::{Client, ClientChannel, ClientState};
use duplex_client_driver_worker::process::Process;
use duplex_core::{ClientSide, Peer};
use reman_protocol_client::{
    ecosystem_client, host_client, package_manager_client, registry_client, vcs_client,
    worker_client,
};

use super::super::credential::CredentialSet;
use super::super::kind::WorkerKind;
use super::WorkerDriver;
use super::peer::KindPeer;
use super::response::{CallEnd, Response};

pub struct ChannelSet {
    pub(super) root: String,
    pub(super) worker: usize,
    pub(super) credentials: CredentialSet,
    pub(super) version_refusal: Arc<Mutex<Option<String>>>,
    kinds: OnceCell<Vec<WorkerKind>>,
    pub(super) ecosystem: OnceCell<ClientChannel<ecosystem_client::Reman, WorkerDriver>>,
    pub(super) package_manager:
        OnceCell<ClientChannel<package_manager_client::Reman, WorkerDriver>>,
    pub(super) registry: OnceCell<ClientChannel<registry_client::Reman, WorkerDriver>>,
    pub(super) vcs: OnceCell<ClientChannel<vcs_client::Reman, WorkerDriver>>,
    pub(super) host: OnceCell<ClientChannel<host_client::Reman, WorkerDriver>>,
}

impl ChannelSet {
    /// A worker accepts a channel as soon as it reads its opening.
    const OPEN_WAIT: Duration = Duration::from_secs(10);

    pub(super) fn new(
        root: String,
        worker: usize,
        credentials: CredentialSet,
        version_refusal: Arc<Mutex<Option<String>>>,
    ) -> Self {
        ChannelSet {
            root,
            worker,
            credentials,
            version_refusal,
            kinds: OnceCell::new(),
            ecosystem: OnceCell::new(),
            package_manager: OnceCell::new(),
            registry: OnceCell::new(),
            vcs: OnceCell::new(),
            host: OnceCell::new(),
        }
    }

    pub(super) async fn request_description(
        &self,
        process: &Process<WorkerDriver>,
    ) -> Response<worker_client::DescribeResponse, worker_client::Failure> {
        let client =
            Client::<worker_client::Reman, _>::new(process.transport(), ChannelOptions::default());

        self.record_version_refusal(&client);

        let channel = match client.connect() {
            Ok(channel) => channel,
            Err(error) => {
                return Response::End(CallEnd::new(
                    process,
                    format!("opening its channel: {error}"),
                ));
            }
        };

        if let Err(reason) = Self::wait_for_connection(&channel).await {
            return Response::End(CallEnd::new(
                process,
                format!("{reason}; a reman 2.0 worker serves it"),
            ));
        }

        let response = match channel.send(&worker_client::Describe {}) {
            Ok(response) => response,
            Err(error) => return Response::End(CallEnd::new(process, error.to_string())),
        };

        match response.await {
            Ok(response) => {
                let kinds = response
                    .protocols
                    .iter()
                    .filter_map(|protocol| WorkerKind::find_protocol(&protocol.name))
                    .collect();
                let _ = self.kinds.set(kinds);

                Response::Value(response)
            }
            Err(duplex_transport::Error::Failure(failure)) => Response::Failure(failure),
            Err(error) => Response::End(CallEnd::explain(process, error).await),
        }
    }

    pub(super) async fn open<P: KindPeer>(
        &self,
        process: &Process<WorkerDriver>,
    ) -> Result<&ClientChannel<P, WorkerDriver>, CallEnd> {
        self.find_channel::<P>(process)
            .await
            .map_err(|error| CallEnd::new(process, format!("{error:#}")))
    }

    async fn find_channel<P: KindPeer>(
        &self,
        process: &Process<WorkerDriver>,
    ) -> Result<&ClientChannel<P, WorkerDriver>> {
        let cell = P::find_channel(self);

        if cell.get().is_none() {
            let protocol = P::KIND.protocol();

            if !self
                .kinds
                .get()
                .is_some_and(|kinds| kinds.contains(&P::KIND))
            {
                bail!("it doesn't describe the protocol {protocol}");
            }

            let mut client = Client::new(process.transport(), ChannelOptions::default());

            self.record_version_refusal(&client);
            P::attach_router(&mut client, self.credentials.scope(self.worker, P::KIND));

            let channel = P::open(client, &self.root)
                .with_context(|| format!("opening the channel of {protocol}"))?;

            Self::wait_for_connection(&channel)
                .await
                .map_err(|reason| anyhow!("it describes the protocol {protocol}, but {reason}"))?;

            let _ = cell.set(channel);
        }

        Ok(cell.get().expect("the channel is set above"))
    }

    fn record_version_refusal<P: Peer<Side = ClientSide>>(&self, client: &Client<P, WorkerDriver>) {
        let version_refusal = Arc::clone(&self.version_refusal);

        client.subscribe_failure(move |failure| {
            if let Some(version) = failure.version_refusal() {
                *version_refusal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = Some(version.to_string());
            }
        });
    }

    async fn wait_for_connection<P: Peer<Side = ClientSide>>(
        channel: &ClientChannel<P, WorkerDriver>,
    ) -> Result<(), String> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let sender = Rc::new(RefCell::new(Some(sender)));
        let settle = move |outcome: Result<(), String>| {
            if let Some(sender) = sender.borrow_mut().take() {
                let _ = sender.send(outcome);
            }
        };
        let ack_settle = settle.clone();
        let failure_settle = settle.clone();
        let hooks = [
            channel.subscribe_ack(move |_| ack_settle(Ok(()))),
            channel.subscribe_failure(move |failure| {
                failure_settle(Err(format!("its opening failed: {:?}", failure.reason())));
            }),
            channel.subscribe_close(move |end| {
                settle(Err(format!("its channel closed: {:?}", end.reason())));
            }),
        ];
        let outcome = match channel.state() {
            ClientState::Active(_) => Ok(()),
            _ => match tokio::time::timeout(Self::OPEN_WAIT, receiver).await {
                Ok(outcome) => outcome.unwrap_or_else(|_| Err("its channel stopped".to_owned())),
                Err(_) => Err(format!(
                    "didn't accept its channel within {} s",
                    Self::OPEN_WAIT.as_secs()
                )),
            },
        };

        for hook in hooks {
            channel.remove_hook(hook);
        }

        outcome
    }
}
