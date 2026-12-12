mod memory;

use std::path::{Path, PathBuf};

use anyhow::Result;
pub use memory::{MemoryCheckout, MemoryVcs};

pub trait VersionControl: Send + Sync {
    fn open(&self, folder: &Path) -> Result<Box<dyn Checkout>>;
}

/// Revisions are commit ids or names such as `HEAD~2` and tags; paths are relative to the opened folder.
pub trait Checkout {
    fn workdir(&self) -> Result<PathBuf>;

    fn resolve(&self, revision: &str) -> Result<String>;

    fn head(&self) -> Result<String> {
        self.resolve("HEAD")
    }

    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool>;

    fn last_commit_of(&self, path: &Path) -> Result<Option<String>>;

    /// Includes uncommitted changes.
    fn diff_paths(&self, base: &str) -> Result<Vec<PathBuf>>;

    fn show(&self, revision: &str, path: &Path) -> Result<Option<String>>;

    fn tag_commit(&self, tag: &str) -> Result<Option<String>>;

    fn has_tag(&self, tag: &str) -> Result<bool>;

    /// Includes untracked files.
    fn status(&self) -> Result<Vec<PathBuf>>;

    /// Whether the index (or the last commit) has the file.
    fn is_tracked(&self, path: &Path) -> Result<bool>;

    /// Uses the remote `origin`.
    fn remote_url(&self) -> Option<String>;
}

pub struct CommitId;

impl CommitId {
    const SHORT_LENGTH: usize = 10;

    pub fn short(id: &str) -> &str {
        &id[..id.len().min(Self::SHORT_LENGTH)]
    }
}
