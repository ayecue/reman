use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};

use super::request::{HttpBody, HttpRequest, HttpResponse};
use super::retry::{RetryDecision, RetryListener, RetryNotice, RetryPolicy};

/// HTTPS uses rustls with Mozilla roots and `HTTPS_PROXY`, `HTTP_PROXY` or `ALL_PROXY`.
#[derive(Clone)]
pub struct HttpClient {
    agent: ureq::Agent,
    transfer_agent: ureq::Agent,
    notices: Option<RetryListener>,
}

impl HttpClient {
    pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
    pub const TRANSFER_TIMEOUT: Duration = Duration::from_secs(600);

    pub fn new() -> Self {
        HttpClient {
            agent: Self::create_agent(Self::REQUEST_TIMEOUT),
            transfer_agent: Self::create_agent(Self::TRANSFER_TIMEOUT),
            notices: None,
        }
    }

    pub fn with_notices(mut self, notices: impl Fn(&RetryNotice) + Send + Sync + 'static) -> Self {
        self.notices = Some(Arc::new(notices));

        self
    }

    fn create_agent(timeout: Duration) -> ureq::Agent {
        // ring, the provider the workspace builds rustls with; rustls deprecates it for its lack of post-quantum key
        // exchange.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(Arc::new(provider))
            .build();

        ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .build()
            .new_agent()
    }

    /// Uses `RetryPolicy::STANDARD`; returns `None` for HTTP 404.
    pub fn get(&self, url: &str, byte_limit: u64) -> Result<Option<Vec<u8>>> {
        let request = HttpRequest::new("GET", url);
        let notices = self.notices.clone();
        let response = self
            .retry(
                &request,
                &RetryPolicy::STANDARD,
                &mut |notice| {
                    if let Some(notices) = &notices {
                        notices(notice);
                    }
                },
                || self.send_attempt(&self.transfer_agent, &request, None, byte_limit),
            )
            .with_context(|| format!("downloading {url}"))?;

        match response.status {
            404 => Ok(None),
            200..=299 => Ok(Some(response.body)),
            status => bail!("downloading {url}: HTTP {status}"),
        }
    }
}

impl HttpClient {
    /// Sends one attempt and returns every HTTP status as a response.
    pub fn send(
        &self,
        request: &HttpRequest,
        authorization: Option<&str>,
        byte_limit: u64,
    ) -> Result<HttpResponse> {
        let agent = match request.body {
            HttpBody::File(_) => &self.transfer_agent,
            HttpBody::Empty | HttpBody::Bytes(_) => &self.agent,
        };

        self.send_attempt(agent, request, authorization, byte_limit)
    }

    /// Returns the last response when `policy` stops retries.
    pub fn send_with_retries(
        &self,
        request: &HttpRequest,
        authorization: Option<&str>,
        byte_limit: u64,
        policy: &RetryPolicy,
        notices: &mut dyn FnMut(&RetryNotice),
    ) -> Result<HttpResponse> {
        self.retry(request, policy, notices, || {
            self.send(request, authorization, byte_limit)
        })
    }

    fn send_attempt(
        &self,
        agent: &ureq::Agent,
        request: &HttpRequest,
        authorization: Option<&str>,
        byte_limit: u64,
    ) -> Result<HttpResponse> {
        let mut builder = ureq::http::Request::builder()
            .method(request.method.as_str())
            .uri(&request.url);

        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }

        if let Some(authorization) = authorization {
            builder = builder.header("Authorization", authorization);
        }

        let describe = || format!("{} {}", request.method, request.url);
        let mut response = match &request.body {
            HttpBody::Empty => agent.run(builder.body(())?),
            HttpBody::Bytes(bytes) => agent.run(builder.body(bytes.as_slice())?),
            HttpBody::File(path) => {
                let file = std::fs::File::open(path)
                    .with_context(|| format!("reading {}", path.display()))?;

                agent.run(builder.body(file)?)
            }
        }
        .with_context(describe)?;
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        let body = response
            .body_mut()
            .with_config()
            .limit(byte_limit)
            .read_to_vec()
            .with_context(describe)?;

        Ok(HttpResponse {
            status: response.status().as_u16(),
            headers,
            body,
        })
    }

    fn retry(
        &self,
        request: &HttpRequest,
        policy: &RetryPolicy,
        notices: &mut dyn FnMut(&RetryNotice),
        mut attempt_once: impl FnMut() -> Result<HttpResponse>,
    ) -> Result<HttpResponse> {
        let mut wait_total = Duration::ZERO;
        let mut attempt = 0;

        loop {
            attempt += 1;

            let response = match attempt_once() {
                Ok(response) => response,
                Err(error) => {
                    let transient = Self::is_transient(&error);
                    let Some(wait) = policy.decide_failure(request, transient, attempt, wait_total)
                    else {
                        return Err(error);
                    };

                    Self::wait(
                        wait,
                        &format!(
                            "{} {} failed ({})",
                            request.method,
                            request.url,
                            error.root_cause()
                        ),
                        notices,
                    );
                    wait_total += wait;

                    continue;
                }
            };

            match policy.decide(request, &response, attempt, wait_total, SystemTime::now()) {
                RetryDecision::Accept => return Ok(response),
                RetryDecision::GiveUp(reason) => {
                    notices(&RetryNotice::Stop { reason });

                    return Ok(response);
                }
                RetryDecision::Wait(wait) => {
                    Self::wait(
                        wait,
                        &format!(
                            "{} {} returned HTTP {}",
                            request.method, request.url, response.status
                        ),
                        notices,
                    );
                    wait_total += wait;
                }
            }
        }
    }

    /// Reports the wait when it starts and at least every `RetryNotice::INTERVAL` of it.
    fn wait(wait: Duration, reason: &str, notices: &mut dyn FnMut(&RetryNotice)) {
        let until = SystemTime::now() + wait;

        loop {
            let remainder = until.duration_since(SystemTime::now()).unwrap_or_default();

            if remainder.is_zero() {
                break;
            }

            notices(&RetryNotice::Wait {
                until,
                reason: reason.to_owned(),
            });
            std::thread::sleep(remainder.min(RetryNotice::INTERVAL));
        }
    }
}

impl HttpClient {
    fn is_transient(error: &anyhow::Error) -> bool {
        error.chain().any(|cause| {
            if let Some(error) = cause.downcast_ref::<ureq::Error>() {
                return matches!(error, ureq::Error::Timeout(_))
                    || matches!(error, ureq::Error::Io(io) if Self::is_transient_io(io));
            }

            cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(Self::is_transient_io)
        })
    }

    fn is_transient_io(error: &std::io::Error) -> bool {
        use std::io::ErrorKind;

        matches!(
            error.kind(),
            ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::UnexpectedEof
                | ErrorKind::TimedOut
        )
    }
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}
