mod memory;

use std::path::{Path, PathBuf};

use anyhow::Result;
pub use memory::{MemoryCheckout, MemoryVcs};

pub trait VersionControl: Send + Sync {
    fn name(&self) -> &str;

    fn open(&self, folder: &Path) -> Result<Box<dyn Checkout>>;
}

/// Revisions are commit ids or names such as `HEAD` and tags; paths are relative to the opened folder.
pub trait Checkout {
    fn workdir(&self) -> Result<PathBuf>;

    /// `None` when the revision names no commit.
    fn resolve(&self, revision: &str) -> Result<Option<String>>;

    fn head(&self) -> Result<Option<String>> {
        self.resolve("HEAD")
    }

    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool>;

    fn last_commit_of(&self, path: &Path) -> Result<Option<String>>;

    /// Includes uncommitted changes.
    fn diff_paths(&self, base: &str) -> Result<Vec<PathBuf>>;

    fn show(&self, revision: &str, path: &Path) -> Result<Option<String>>;

    /// The default returns the bytes of `show`, which are wrong for a file that isn't UTF-8.
    fn read(&self, revision: &str, path: &Path) -> Result<Option<Vec<u8>>> {
        Ok(self.show(revision, path)?.map(String::into_bytes))
    }

    /// The texts of the path along the first-parent history of the revision, newest first.
    fn file_history(&self, revision: &str, path: &Path) -> Result<Vec<FileSpan>>;

    fn tag_commit(&self, tag: &str) -> Result<Option<String>>;

    /// Includes untracked files.
    fn status(&self) -> Result<Vec<PathBuf>>;

    /// In-memory checkouts use the last commit as their index.
    fn is_tracked(&self, path: &Path) -> Result<bool>;

    /// Uses the remote `origin`.
    fn remote_url(&self) -> Option<String>;
}

/// Consecutive first-parent commits with identical file text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileSpan {
    pub newest: String,
    pub oldest: String,
    /// `None` where the file is absent.
    pub text: Option<String>,
}

pub struct CommitId;

impl CommitId {
    const SHORT_LENGTH: usize = 10;

    pub fn short(id: &str) -> &str {
        &id[..id.len().min(Self::SHORT_LENGTH)]
    }
}
