mod memory;

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
pub use memory::{MemoryHost, MemoryRelease};
use reman_http::AuthorizedClient;

pub trait Host: Send + Sync {
    fn name(&self) -> &str;

    /// Repository identifiers are host-specific, for example `owner/name`.
    fn find_repository(&self, remote_url: &str) -> Option<String>;

    /// Environment variables that can supply the publication token.
    fn token_variables(&self) -> &[&str];

    /// The origins reman sends the token to.
    fn token_origins(&self) -> Vec<String>;

    /// The `Authorization` value with `{token}` for the token.
    fn authorization(&self) -> &str;

    /// Requests go through `client`, which adds the token when reman has one.
    fn connect(
        &self,
        repository: &str,
        client: Arc<dyn AuthorizedClient>,
    ) -> Result<Box<dyn RemoteRepository>>;
}

pub trait RemoteRepository {
    fn has_tag(&self, tag: &str) -> Result<bool>;

    fn has_release(&self, tag: &str) -> Result<bool>;

    fn create_tag(&self, release: &Release<'_>) -> Result<()>;

    fn create_release(&self, release: &Release<'_>) -> Result<()>;

    /// The tag's release exists.
    fn release_assets(&self, tag: &str) -> Result<Vec<String>>;

    /// Fails when the release has an asset of this name.
    fn upload_asset(&self, tag: &str, name: &str, path: &Path) -> Result<()>;
}

pub struct Release<'a> {
    pub tag: &'a str,
    pub commit: &'a str,
    pub title: &'a str,
    pub notes: &'a str,
    pub draft: bool,
    pub latest: bool,
}
