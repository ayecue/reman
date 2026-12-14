use std::borrow::Cow;

use anyhow::{Result, bail};
use reman_http::{AuthorizedClient, HttpClient, HttpRequest};
use reman_pm_core::{Registry, UploadFailure};

/// Lookups go through reman, which adds the token for private packages.
pub struct NpmRegistry {
    url: Cow<'static, str>,
}

impl NpmRegistry {
    /// Set in a GitHub Actions job with `id-token: write`, whose identity npm's trusted publishing accepts.
    pub const IDENTITY_VARIABLE: &str = "ACTIONS_ID_TOKEN_REQUEST_URL";
    pub const NAME: &str = "npm";
    pub const NPMJS: NpmRegistry = NpmRegistry {
        url: Cow::Borrowed("https://registry.npmjs.org"),
    };

    pub fn new(url: &str) -> Self {
        NpmRegistry {
            url: Cow::Owned(url.trim_end_matches('/').to_owned()),
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// `@scope/name` as `@scope%2fname`, the form npm's registry API takes.
    pub fn encode_name(name: &str) -> String {
        name.replace('/', "%2f")
    }

    pub fn create_token_configuration(&self) -> String {
        let address = self
            .url
            .split_once("://")
            .map_or(self.url.as_ref(), |(_, address)| address);

        format!("//{address}/:_authToken=${{NODE_AUTH_TOKEN}}\n")
    }

    fn is_duplicate(output: &str) -> bool {
        let text = output.split_whitespace().collect::<Vec<_>>().join(" ");

        (text.contains("E409") && text.contains("Cannot publish over previously"))
            || text.contains("You cannot publish over the previously published versions")
    }
}

impl Registry for NpmRegistry {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn token_variables(&self) -> &[&str] {
        &["NODE_AUTH_TOKEN", "NPM_TOKEN"]
    }

    fn token_origins(&self) -> Vec<String> {
        vec![self.url.clone().into_owned()]
    }

    fn authorization(&self) -> &str {
        "Bearer {token}"
    }

    fn identity_variables(&self) -> &[&str] {
        &[Self::IDENTITY_VARIABLE]
    }

    /// Uncached, so a version published moments before counts.
    fn has_version(
        &self,
        _http: &HttpClient,
        client: &dyn AuthorizedClient,
        name: &str,
        version: &str,
    ) -> Result<bool> {
        let url = format!("{}/{}/{version}", self.url, Self::encode_name(name));
        let request = HttpRequest::new("GET", &url).header("Cache-Control", "no-cache");
        let response = client.send(request)?;

        match response.status {
            200 => Ok(true),
            404 => Ok(false),
            status => bail!("{url} answered HTTP {status}"),
        }
    }

    fn classify_failure(&self, output: &str) -> UploadFailure {
        if Self::is_duplicate(output) {
            UploadFailure::Duplicate
        } else {
            UploadFailure::Other
        }
    }
}
