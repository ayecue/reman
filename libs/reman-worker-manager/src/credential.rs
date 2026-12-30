use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use duplex_channel::{NextMessage, StreamResponder};
use reman_http::{
    HttpBody, HttpClient, HttpRequest, HttpResponse, Origin, RetryNotice, RetryPolicy,
};
use reman_protocol_client::{host_client, registry_client};
use reman_schema::reman::{self, HttpHeader};

use super::description::CredentialDescription;
use super::kind::WorkerKind;

/// Workers can use only their own registry and host credentials, and only at declared origins.
#[derive(Clone, Default)]
pub struct CredentialSet {
    credentials: Arc<Mutex<BTreeMap<CredentialKey, Credential>>>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct CredentialKey {
    worker: usize,
    kind: WorkerKind,
    name: String,
}

struct Credential {
    origins: Vec<Origin>,
    authorization: String,
    token: Option<String>,
}

#[derive(Clone)]
pub struct CredentialScope {
    credentials: CredentialSet,
    worker: usize,
    kind: WorkerKind,
    http: Arc<OnceLock<HttpClient>>,
}

pub struct RequestRouter {
    scope: CredentialScope,
}

impl CredentialSet {
    const RESPONSE_LIMIT: u64 = 48 << 20;
    const TOKEN: &str = "{token}";

    /// Declares a registry or host without setting its token.
    pub fn declare(
        &self,
        worker: usize,
        kind: WorkerKind,
        description: &CredentialDescription,
    ) -> Result<()> {
        let origins = description
            .token_origins
            .iter()
            .map(|origin| {
                let canonical = Origin::parse(origin).with_context(|| {
                    format!(
                        "the token origin `{origin}` of the {kind} {}",
                        description.name
                    )
                })?;

                if canonical.as_str() != origin {
                    bail!(
                        "the token origin `{origin}` of the {kind} {} is no origin; `{}` is",
                        description.name,
                        canonical.as_str()
                    );
                }

                Ok(canonical)
            })
            .collect::<Result<Vec<_>>>()?;

        if !description.authorization.contains(Self::TOKEN) {
            bail!(
                "the authorization `{}` of the {kind} {} has no `{}`",
                description.authorization,
                description.name,
                Self::TOKEN
            );
        }

        self.lock().insert(
            CredentialKey {
                worker,
                kind,
                name: description.name.clone(),
            },
            Credential {
                origins,
                authorization: description.authorization.clone(),
                token: None,
            },
        );

        Ok(())
    }

    pub fn set_token(
        &self,
        worker: usize,
        kind: WorkerKind,
        name: &str,
        token: &str,
    ) -> Result<()> {
        let mut credentials = self.lock();
        let credential = credentials
            .get_mut(&CredentialKey {
                worker,
                kind,
                name: name.to_owned(),
            })
            .with_context(|| format!("no worker declares the {kind} `{name}`"))?;

        credential.token = Some(token.to_owned());

        Ok(())
    }

    pub fn scope(&self, worker: usize, kind: WorkerKind) -> CredentialScope {
        CredentialScope {
            credentials: self.clone(),
            worker,
            kind,
            http: Arc::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<CredentialKey, Credential>> {
        self.credentials
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
}

impl CredentialScope {
    /// Returns `None` without a token; rejects undeclared credentials and origins, and worker `Authorization`.
    pub fn authorize(&self, request: &HttpRequest, credential: &str) -> Result<Option<String>> {
        if request
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        {
            bail!("a worker's request sets no `Authorization`: reman sets it");
        }

        let credentials = self.credentials.lock();
        let credential_record = credentials
            .get(&CredentialKey {
                worker: self.worker,
                kind: self.kind,
                name: credential.to_owned(),
            })
            .with_context(|| format!("the worker serves no {} `{credential}`", self.kind))?;
        let origin = Origin::parse(&request.url)?;

        if !credential_record.origins.contains(&origin) {
            bail!(
                "the {} {credential} declares no token origin {}: reman sends its requests to {}",
                self.kind,
                origin.as_str(),
                if credential_record.origins.is_empty() {
                    "no origin".to_owned()
                } else {
                    credential_record
                        .origins
                        .iter()
                        .map(Origin::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            );
        }

        Ok(credential_record.token.as_ref().map(|token| {
            credential_record
                .authorization
                .replace(CredentialSet::TOKEN, token)
        }))
    }

    /// Uses `RetryPolicy::STANDARD` and logs the end of retries.
    pub fn send(
        &self,
        request: &HttpRequest,
        credential: &str,
        notices: &mut dyn FnMut(&RetryNotice),
    ) -> Result<HttpResponse> {
        let authorization = self.authorize(request, credential)?;

        self.http.get_or_init(HttpClient::new).send_with_retries(
            request,
            authorization.as_deref(),
            CredentialSet::RESPONSE_LIMIT,
            &RetryPolicy::STANDARD,
            &mut |notice| {
                if let RetryNotice::Stop { .. } = notice {
                    eprintln!("note: {}", notice.describe());
                }

                notices(notice);
            },
        )
    }
}

impl RequestRouter {
    pub fn new(scope: CredentialScope) -> Self {
        RequestRouter { scope }
    }

    fn convert_request(request: reman::HttpRequest) -> (HttpRequest, String) {
        (
            HttpRequest {
                method: request.method,
                url: request.url,
                headers: request
                    .headers
                    .into_iter()
                    .map(|header| (header.name, header.value))
                    .collect(),
                body: match request.body {
                    reman::HttpBody::Empty => HttpBody::Empty,
                    reman::HttpBody::Bytes(bytes) => HttpBody::Bytes(bytes.0),
                    reman::HttpBody::File { path } => HttpBody::File(path.into()),
                },
            },
            request.credential,
        )
    }

    fn convert_response(response: HttpResponse) -> reman::HttpResponse {
        reman::HttpResponse {
            status: response.status,
            headers: response
                .headers
                .into_iter()
                .map(|(name, value)| HttpHeader { name, value })
                .collect(),
            body: response.body.into(),
        }
    }

    /// Sends on a blocking thread so the channel thread can stream waits.
    fn serve<W: 'static, O: 'static>(
        &self,
        request: reman::HttpRequest,
        responder: StreamResponder<(), O, W, Infallible>,
        create_wait: impl Fn(u64, String) -> W + 'static,
        create_response: impl FnOnce(reman::HttpResponse) -> O + 'static,
        create_failure: impl FnOnce(String) -> O + 'static,
    ) {
        let scope = self.scope.clone();
        let (request, credential) = Self::convert_request(request);
        let (waits, mut wait_receiver) = tokio::sync::mpsc::unbounded_channel();

        tokio::task::spawn_local(async move {
            let mut request_task = tokio::task::spawn_blocking(move || {
                scope.send(&request, &credential, &mut |notice| {
                    if let RetryNotice::Wait { until, reason } = notice {
                        let _ = waits.send((*until, reason.clone()));
                    }
                })
            });
            let mut writer = responder.start_items();
            let response = loop {
                tokio::select! {
                    Some((until, reason)) = wait_receiver.recv() => {
                        let until = until
                            .duration_since(SystemTime::UNIX_EPOCH)
                            .map_or(0, |since| since.as_millis().try_into().unwrap_or(u64::MAX));

                        if writer.send(create_wait(until, reason)).await.is_err() {
                            return;
                        }
                    }
                    response = &mut request_task => break response,
                }
            };

            writer.end(match response {
                Ok(Ok(response)) => create_response(Self::convert_response(response)),
                Ok(Err(error)) => create_failure(format!("{error:#}")),
                Err(error) => create_failure(format!("the request stopped: {error}")),
            });
        });
    }
}

macro_rules! request_router {
    ($($protocol:ident),*) => {
        $(
            impl $protocol::RemanRouter for RequestRouter {
                fn handle_send_request(
                    &self,
                    message: $protocol::SendRequest,
                    responder: StreamResponder<
                        (),
                        $protocol::RequestOutcome,
                        $protocol::RequestWait,
                        Infallible,
                    >,
                    _next: NextMessage<$protocol::SendRequest>,
                ) {
                    self.serve(
                        message.request,
                        responder,
                        |until, reason| $protocol::RequestWait { until, reason },
                        |response| $protocol::RequestOutcome::Response { response },
                        |reason| $protocol::RequestOutcome::Failed { reason },
                    );
                }
            }
        )*
    };
}

request_router!(registry_client, host_client);
