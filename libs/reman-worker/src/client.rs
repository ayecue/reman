use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, anyhow};
use duplex_channel::{ResponseWriter, WeakChannel};
use duplex_core::Peer;
use duplex_tokio::{CallStream, LocalCaller};
use reman_http::{
    AuthorizedClient, HttpBody, HttpRequest, HttpResponse, RetryListener, RetryNotice,
};
#[cfg(feature = "host")]
use reman_protocol_provider::host_provider;
#[cfg(feature = "registry")]
use reman_protocol_provider::registry_provider;
use reman_schema::reman::{self, HttpHeader};

use super::WorkerDriver;

pub struct RemanClient<P: RequestPeer> {
    caller: LocalCaller<WeakChannel<P, WorkerDriver>>,
    credential: String,
    listener: RetryListener,
}

pub trait RequestPeer: Peer + Sized + 'static {
    fn send_request(
        caller: &LocalCaller<WeakChannel<Self, WorkerDriver>>,
        request: reman::HttpRequest,
    ) -> CallStream<RetryNotice, Result<reman::HttpResponse, String>>;
}

impl<P: RequestPeer> RemanClient<P> {
    const WAIT_CAPACITY: usize = 4;

    /// The channel's thread must run a `LocalSet`.
    pub fn new(channel: WeakChannel<P, WorkerDriver>) -> Self {
        RemanClient {
            caller: LocalCaller::serve(channel),
            credential: String::new(),
            listener: Arc::new(|_| {}),
        }
    }

    /// `create_notice` receives retry deadlines as milliseconds since the Unix epoch.
    pub fn for_stream<I: Send + 'static>(
        &self,
        credential: &str,
        writer: &ResponseWriter<I>,
        create_notice: impl Fn(u64, String) -> I + Send + Sync + 'static,
    ) -> Self {
        let writer = writer.clone();

        RemanClient {
            caller: self.caller.clone(),
            credential: credential.to_owned(),
            listener: Arc::new(move |notice| {
                if let RetryNotice::Wait { until, reason } = notice {
                    let until = until
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .map_or(0, |since| since.as_millis().try_into().unwrap_or(u64::MAX));

                    // A cancelled call fails at its next item.
                    let _ = writer.send(create_notice(until, reason.clone()));
                }
            }),
        }
    }

    #[cfg(feature = "registry")]
    pub fn listener(&self) -> &RetryListener {
        &self.listener
    }

    fn convert_request(&self, request: HttpRequest) -> reman::HttpRequest {
        reman::HttpRequest {
            method: request.method,
            url: request.url,
            headers: request
                .headers
                .into_iter()
                .map(|(name, value)| HttpHeader { name, value })
                .collect(),
            body: match request.body {
                HttpBody::Empty => reman::HttpBody::Empty,
                HttpBody::Bytes(bytes) => reman::HttpBody::Bytes(bytes.into()),
                HttpBody::File(path) => reman::HttpBody::File {
                    path: path.to_string_lossy().into_owned(),
                },
            },
            credential: self.credential.clone(),
        }
    }

    fn convert_wait(until: u64, reason: String) -> RetryNotice {
        RetryNotice::Wait {
            until: SystemTime::UNIX_EPOCH + Duration::from_millis(until),
            reason,
        }
    }
}

impl<P: RequestPeer> Clone for RemanClient<P> {
    fn clone(&self) -> Self {
        RemanClient {
            caller: self.caller.clone(),
            credential: self.credential.clone(),
            listener: Arc::clone(&self.listener),
        }
    }
}

impl<P: RequestPeer> AuthorizedClient for RemanClient<P> {
    /// Blocks the handler thread until reman responds.
    fn send(&self, request: HttpRequest) -> Result<HttpResponse> {
        let mut stream = P::send_request(&self.caller, self.convert_request(request));

        while let Some(notice) = stream
            .receive_sync()
            .context("relaying the request to reman")?
        {
            (self.listener)(&notice);
        }

        let response = stream
            .finish_sync()
            .context("relaying the request to reman")?
            .map_err(|reason| anyhow!("reman sent no request: {reason}"))?;

        Ok(HttpResponse {
            status: response.status,
            headers: response
                .headers
                .into_iter()
                .map(|header| (header.name, header.value))
                .collect(),
            body: response.body.0,
        })
    }
}

macro_rules! request_peer {
    ($protocol:ident if $feature:literal) => {
        #[cfg(feature = $feature)]
        impl RequestPeer for $protocol::Worker {
            fn send_request(
                caller: &LocalCaller<WeakChannel<Self, WorkerDriver>>,
                request: reman::HttpRequest,
            ) -> CallStream<RetryNotice, Result<reman::HttpResponse, String>> {
                caller.call_stream(
                    RemanClient::<Self>::WAIT_CAPACITY,
                    move |channel, writer| async move {
                        let mut stream = channel
                            .upgrade()
                            .ok_or("the channel is closed")?
                            .send(&$protocol::SendRequest { request })
                            .map_err(|error| error.to_string())?;

                        while let Some(wait) = stream.next().await {
                            let wait = wait.map_err(|error| error.to_string())?;

                            writer
                                .send(RemanClient::<Self>::convert_wait(wait.until, wait.reason))
                                .await
                                .map_err(|cancellation| cancellation.to_string())?;
                        }

                        match stream.end().await.map_err(|error| error.to_string())? {
                            $protocol::RequestOutcome::Response { response } => Ok(response),
                            $protocol::RequestOutcome::Failed { reason } => Err(reason),
                        }
                    },
                )
            }
        }
    };
}

request_peer!(registry_provider if "registry");
request_peer!(host_provider if "host");
