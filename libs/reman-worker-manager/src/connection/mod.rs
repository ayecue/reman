mod channel_set;
mod peer;
mod response;
mod start;

use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow};
use duplex_channel::{Exchange, OutboundMessage, PendingResponse, ResponseStream};
use duplex_client_driver_stream::StreamDriver;
use duplex_client_driver_worker::process::{ClientProcess, Process};
use duplex_core::{Message, Protocol};
use reman_protocol_client::worker_client;
use typecast_binary::Binary;

pub use self::channel_set::ChannelSet;
pub use self::peer::KindPeer;
pub use self::response::WorkerFailure;
use self::response::{CallEnd, Response};
use self::start::WorkerThread;
pub use self::start::{InProcessWorker, WorkerStart};
use super::credential::CredentialSet;
use super::description::WorkerDescription;
use super::exit::ExitDescription;

type WorkerDriver = StreamDriver<ClientProcess>;

/// Dropping the connection stops the worker.
pub struct WorkerConnection {
    name: String,
    origin: String,
    thread: WorkerThread,
    version_refusal: Arc<Mutex<Option<String>>>,
    description: WorkerDescription,
}

impl WorkerConnection {
    const STREAM_CAPACITY: usize = 64;

    /// `root` is both the process directory and each protocol's session root.
    pub fn start(
        name: &str,
        start: &WorkerStart,
        root: &Path,
        worker: usize,
        credentials: &CredentialSet,
    ) -> Result<Self> {
        let origin = start.describe_origin();
        let version_refusal = Arc::new(Mutex::new(None));
        let channel_root = root.to_string_lossy().into_owned();
        let channel_credentials = credentials.clone();
        let channel_version_refusal = Arc::clone(&version_refusal);
        let thread = start
            .start(name, root, move || {
                ChannelSet::new(
                    channel_root,
                    worker,
                    channel_credentials,
                    channel_version_refusal,
                )
            })
            .with_context(|| format!("starting the worker {name} ({origin})"))?;
        let mut connection = WorkerConnection {
            name: name.to_owned(),
            origin,
            thread,
            version_refusal,
            description: WorkerDescription::default(),
        };

        connection.description = connection.request_description()?;

        Ok(connection)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &WorkerDescription {
        &self.description
    }

    /// The outer error is the connection's; the inner error is the worker's response.
    pub fn call<P, M, T>(&self, message: M) -> Result<Result<T, WorkerFailure>>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange: Exchange<Handle = PendingResponse<T, P::Failure>>>
            + Send
            + 'static,
        T: Send + 'static,
    {
        let operation = Self::name_operation::<M>();
        let response = self.run(move |state| async move {
            let (process, channels) = &*state;
            let response = match channels.open::<P>(process).await.and_then(|channel| {
                channel
                    .send(&message)
                    .map_err(|error| CallEnd::new(process, error.to_string()))
            }) {
                Ok(response) => response,
                Err(end) => return Response::End(end),
            };

            match response.await {
                Ok(value) => Response::Value(value),
                Err(error) => CallEnd::convert(process, error).await,
            }
        });

        self.settle(&operation, response, || {
            format!(
                "gave no response to {operation} within {}",
                Self::describe_timeout::<M>()
            )
        })
        .map(|response| response.map_err(P::convert_failure))
    }

    /// The outer error is the connection's; the inner error is the worker's response.
    pub fn call_stream<P, M, I>(
        &self,
        message: M,
        receive: &mut dyn FnMut(I),
    ) -> Result<Result<(), WorkerFailure>>
    where
        P: KindPeer,
        M: OutboundMessage<Binary>
            + Message<Sender = P, Exchange: Exchange<Handle = ResponseStream<(), (), I, P::Failure>>>
            + Send
            + 'static,
        I: Send + 'static,
    {
        let operation = Self::name_operation::<M>();
        let mut stream = self.thread.caller().call_stream(
            Self::STREAM_CAPACITY,
            move |state, writer| async move {
                let (process, channels) = &*state;
                let mut stream = match channels.open::<P>(process).await.and_then(|channel| {
                    channel
                        .send(&message)
                        .map_err(|error| CallEnd::new(process, error.to_string()))
                }) {
                    Ok(stream) => stream,
                    Err(end) => return Response::End(end),
                };

                while let Some(item) = stream.next().await {
                    let item = match item {
                        Ok(item) => item,
                        Err(error) => return CallEnd::convert(process, error).await,
                    };

                    if writer.send(item).await.is_err() {
                        return Response::End(CallEnd::new(
                            process,
                            "reman stopped reading the response".to_owned(),
                        ));
                    }
                }

                match stream.end().await {
                    Ok(()) => Response::Value(()),
                    Err(error) => CallEnd::convert(process, error).await,
                }
            },
        );
        let response = loop {
            match stream.receive_sync() {
                Ok(Some(item)) => receive(item),
                Ok(None) => {
                    break stream
                        .finish_sync()
                        .unwrap_or_else(|error| Response::End(CallEnd::from_call(error)));
                }
                Err(error) => break Response::End(CallEnd::from_call(error)),
            }
        };

        self.settle(&operation, response, || {
            format!(
                "made no progress on {operation} within {}",
                Self::describe_timeout::<M>()
            )
        })
        .map(|response| response.map_err(P::convert_failure))
    }

    fn request_description(&self) -> Result<WorkerDescription> {
        let operation = format!("the description on {}", worker_client::RemanWorker::CHANNEL);
        let response = self.run(|state| async move {
            let (process, channels) = &*state;

            channels.request_description(process).await
        });
        let response = self
            .settle(&operation, response, || {
                format!(
                    "gave no response to {operation} within {}",
                    Self::describe_timeout::<worker_client::Describe>()
                )
            })?
            .map_err(|worker_client::Failure::Error { message }| {
                anyhow!(
                    "the worker {} ({}) failed to describe itself: {message}",
                    self.name,
                    self.origin
                )
            })?;

        WorkerDescription::from_response(response).with_context(|| {
            format!(
                "the description of the worker {} ({})",
                self.name, self.origin
            )
        })
    }

    fn run<T: Send + 'static, F: Send + 'static, Fut: Future<Output = Response<T, F>> + 'static>(
        &self,
        job: impl FnOnce(std::rc::Rc<(Process<WorkerDriver>, ChannelSet)>) -> Fut + Send + 'static,
    ) -> Response<T, F> {
        self.thread
            .caller()
            .call_sync(job)
            .unwrap_or_else(|error| Response::End(CallEnd::from_call(error)))
    }

    /// A timeout stops the worker.
    fn settle<T, F>(
        &self,
        operation: &str,
        response: Response<T, F>,
        timeout: impl FnOnce() -> String,
    ) -> Result<Result<T, F>> {
        match response {
            Response::Value(value) => Ok(Ok(value)),
            Response::Failure(failure) => Ok(Err(failure)),
            Response::Timeout => Err(self.stop_after_timeout(&timeout())),
            Response::End(end) => Err(self.describe_end(operation, end)),
        }
    }

    fn name_operation<M>() -> String {
        std::any::type_name::<M>()
            .rsplit("::")
            .next()
            .unwrap_or_default()
            .trim_end_matches("<'_>")
            .to_owned()
    }

    fn describe_timeout<M: Message>() -> String {
        M::TIMEOUT.map_or_else(
            || "its timeout".to_owned(),
            |timeout| match timeout.as_secs() {
                seconds if seconds >= 60 && seconds % 60 == 0 => format!("{} min", seconds / 60),
                seconds => format!("{seconds} s"),
            },
        )
    }

    /// The worker's handler may still run after its call fails.
    fn stop_after_timeout(&self, problem: &str) -> anyhow::Error {
        let stop = match self.thread.stop(Process::<WorkerDriver>::STOP_GRACE) {
            Ok(_) => "reman stopped it".to_owned(),
            Err(error) => format!("reman failed to stop it: {error}"),
        };

        anyhow!(
            "the worker {} ({}) {problem}; {stop}",
            self.name,
            self.origin
        )
    }

    fn describe_end(&self, operation: &str, end: CallEnd) -> anyhow::Error {
        let worker = format!("the worker {} ({})", self.name, self.origin);

        if let Some(version_refusal) = self
            .version_refusal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
        {
            return anyhow!("{worker} is incompatible with this reman: {version_refusal}");
        }

        let stderr_suffix = match end.stderr_tail.trim() {
            "" => String::new(),
            stderr_tail => format!("; its error output:\n{stderr_tail}"),
        };

        match end.exit {
            Some(exit) => anyhow!(
                "{worker} stopped during {operation}: {}{stderr_suffix}",
                ExitDescription::from_exit(&exit)
            ),
            None => anyhow!(
                "{worker} gave no response to {operation}: {}{stderr_suffix}",
                end.reason
            ),
        }
    }
}
