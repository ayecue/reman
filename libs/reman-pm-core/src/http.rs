use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};

/// HTTPS through rustls with the Mozilla roots, and the proxy of `HTTPS_PROXY`, `HTTP_PROXY` or `ALL_PROXY`.
pub struct HttpClient {
    agent: ureq::Agent,
}

impl HttpClient {
    const GLOBAL_TIMEOUT: Duration = Duration::from_secs(600);

    pub fn new() -> Self {
        // ring, the provider octocrab links too; rustls deprecates it for its lack of post-quantum key exchange.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(Arc::new(provider))
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(Self::GLOBAL_TIMEOUT))
            .build()
            .new_agent();

        HttpClient { agent }
    }

    /// `None` when the server has no such file (404).
    pub fn get(&self, url: &str, byte_limit: u64) -> Result<Option<Vec<u8>>> {
        let mut response = match self.agent.get(url).call() {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            Err(error) => return Err(error).with_context(|| format!("downloading {url}")),
        };

        response
            .body_mut()
            .with_config()
            .limit(byte_limit)
            .read_to_vec()
            .map(Some)
            .with_context(|| format!("downloading {url}"))
    }
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}
