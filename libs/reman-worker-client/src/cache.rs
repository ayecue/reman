use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::manifest::PluginBinary;

#[derive(Clone, Debug)]
pub struct PluginCache {
    root: PathBuf,
}

impl PluginCache {
    pub fn new(root: PathBuf) -> Self {
        PluginCache { root }
    }

    pub fn find() -> Result<Self> {
        Self::from_environment(std::env::consts::OS, |name| std::env::var_os(name))
    }

    pub fn from_environment(os: &str, variable: impl Fn(&str) -> Option<OsString>) -> Result<Self> {
        let folder = |name: &str| {
            variable(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let home = || folder("HOME").context("HOME is not set, so reman finds no cache folder");
        let cache = match os {
            "macos" => home()?.join("Library").join("Caches"),
            "windows" => folder("LOCALAPPDATA")
                .context("LOCALAPPDATA is not set, so reman finds no cache folder")?,
            // An XDG path is absolute when it starts with `/`; `is_absolute` would also need a drive on a Windows host.
            _ => match folder("XDG_CACHE_HOME").filter(|path| path.has_root()) {
                Some(path) => path,
                None => home()?.join(".cache"),
            },
        };

        Ok(PluginCache::new(cache.join("reman")))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn binary_path(
        &self,
        name: &str,
        version: &str,
        target: &str,
        binary: &PluginBinary,
    ) -> Result<PathBuf> {
        Ok(self
            .root
            .join("plugins")
            .join(name)
            .join(version)
            .join(target)
            .join(binary.file_name()?))
    }
}
