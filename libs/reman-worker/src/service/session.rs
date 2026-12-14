use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use anyhow::{Result, anyhow};

/// Set before the first call on the handler thread; reman opens each channel once.
#[derive(Clone, Default)]
pub struct SessionFolder {
    folder: Arc<OnceLock<PathBuf>>,
}

impl SessionFolder {
    pub fn set(&self, folder: PathBuf) {
        self.folder.get_or_init(|| folder);
    }

    pub fn read(&self) -> Result<&Path> {
        self.folder
            .get()
            .map(PathBuf::as_path)
            .ok_or_else(|| anyhow!("the channel has no session"))
    }
}
