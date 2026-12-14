use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use reman_host_core::{Host, Release, RemoteRepository};
use reman_http::{AuthorizedClient, HttpBody, HttpRequest};

/// Repository lookup returns the process id for `pid` and an environment value for `env:NAME`.
/// Tags are URLs; `with-authorization:<url>` adds a worker `Authorization` header.
/// `REMAN_PROBE_ORIGINS` limits token origins.
pub struct ProbeHost;

pub struct ProbeRepository {
    client: Arc<dyn AuthorizedClient>,
}

impl ProbeHost {
    pub const AUTHORIZATION_PREFIX: &str = "with-authorization:";
    pub const NAME: &str = "probe";
    pub const ORIGINS_VARIABLE: &str = "REMAN_PROBE_ORIGINS";
    pub const TOKEN_VARIABLE: &str = "REMAN_PROBE_TOKEN";
}

impl Host for ProbeHost {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn find_repository(&self, remote_url: &str) -> Option<String> {
        match remote_url.strip_prefix("env:") {
            Some(name) => std::env::var(name).ok(),
            None if remote_url == "pid" => Some(std::process::id().to_string()),
            None => None,
        }
    }

    fn token_variables(&self) -> &[&str] {
        &[Self::TOKEN_VARIABLE]
    }

    fn token_origins(&self) -> Vec<String> {
        std::env::var(Self::ORIGINS_VARIABLE)
            .map(|origins| origins.split(',').map(str::to_owned).collect())
            .unwrap_or_default()
    }

    fn authorization(&self) -> &str {
        "Probe {token}"
    }

    fn connect(
        &self,
        _repository: &str,
        client: Arc<dyn AuthorizedClient>,
    ) -> Result<Box<dyn RemoteRepository>> {
        Ok(Box::new(ProbeRepository { client }))
    }
}

impl RemoteRepository for ProbeRepository {
    fn has_tag(&self, tag: &str) -> Result<bool> {
        Ok(self.client.send(HttpRequest::new("GET", tag))?.is_success())
    }

    fn has_release(&self, tag: &str) -> Result<bool> {
        let Some(url) = tag.strip_prefix(ProbeHost::AUTHORIZATION_PREFIX) else {
            return Ok(false);
        };
        let request = HttpRequest::new("GET", url).header("Authorization", "Bearer worker");

        Ok(self.client.send(request)?.is_success())
    }

    fn create_tag(&self, _release: &Release<'_>) -> Result<()> {
        Ok(())
    }

    fn create_release(&self, _release: &Release<'_>) -> Result<()> {
        Ok(())
    }

    fn release_assets(&self, _tag: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn upload_asset(&self, tag: &str, _name: &str, path: &Path) -> Result<()> {
        let request = HttpRequest::new("POST", tag).body(HttpBody::File(path.to_owned()));

        self.client.send(request)?;

        Ok(())
    }
}
