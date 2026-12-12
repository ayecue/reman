mod memory;

use anyhow::Result;
pub use memory::{MemoryHost, MemoryRelease};

/// `[repository]` names the hosted repository under the host's name, such as `github = "owner/name"`.
pub trait Host: Send + Sync {
    fn name(&self) -> &str;

    /// The hosted repository a remote URL names, such as `owner/name`.
    fn find_repository(&self, remote_url: &str) -> Option<String>;

    /// Environment variables that can supply the publication token.
    fn token_variables(&self) -> &[&str];

    /// Reads anonymously without a token.
    fn connect(&self, repository: &str, token: Option<&str>) -> Result<Box<dyn RemoteRepository>>;
}

pub trait RemoteRepository {
    fn has_tag(&self, tag: &str) -> Result<bool>;

    fn has_release(&self, tag: &str) -> Result<bool>;

    /// Creates the annotated tag `release.tag` at `release.commit`.
    fn create_tag(&self, release: &Release<'_>) -> Result<()>;

    /// Creates the release of the existing tag `release.tag`.
    fn create_release(&self, release: &Release<'_>) -> Result<()>;
}

pub struct Release<'a> {
    pub tag: &'a str,
    pub commit: &'a str,
    pub title: &'a str,
    pub notes: &'a str,
    pub draft: bool,
    pub latest: bool,
}
