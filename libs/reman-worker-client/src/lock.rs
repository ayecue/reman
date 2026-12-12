use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::manifest::{PluginBinary, PluginManifest};

#[derive(Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginLock {
    pub version: u32,
    #[serde(default)]
    pub plugins: BTreeMap<String, PluginLockEntry>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginLockEntry {
    pub source: String,
    pub version: String,
    pub binaries: BTreeMap<String, PluginBinary>,
}

impl PluginLock {
    pub const FILE_NAME: &str = "reman.lock";
    const HEADER: &str = "# Written by `reman plugins update`; `reman plugins install` downloads the binaries it pins.\n\n";
    pub const VERSION: u32 = 1;

    pub fn new() -> Self {
        PluginLock {
            version: Self::VERSION,
            plugins: BTreeMap::new(),
        }
    }

    pub fn read(root: &Path) -> Result<Self> {
        let path = root.join(Self::FILE_NAME);

        if !path.exists() {
            return Ok(Self::new());
        }

        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;

        Self::parse(&text).with_context(|| format!("parsing {}", Self::FILE_NAME))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let lock: PluginLock = toml::from_str(text)?;

        if lock.version != Self::VERSION {
            bail!(
                "version {} is unknown to this reman, which reads version {}",
                lock.version,
                Self::VERSION
            );
        }

        for (name, plugin) in &lock.plugins {
            for (target, binary) in &plugin.binaries {
                binary
                    .check()
                    .with_context(|| format!("[plugins.{name}.binaries.{target}]"))?;
            }
        }

        Ok(lock)
    }

    pub fn render(&self) -> Result<String> {
        Ok(format!("{}{}", Self::HEADER, toml::to_string(self)?))
    }
}

impl PluginLockEntry {
    pub fn new(source: &str, manifest: PluginManifest) -> Self {
        PluginLockEntry {
            source: source.to_owned(),
            version: manifest.version,
            binaries: manifest.binaries,
        }
    }
}
