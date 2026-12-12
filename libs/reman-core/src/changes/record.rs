use std::path::Path;

use anyhow::{Context, Result};
use indexmap::IndexMap;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseRecord {
    pub date: Date,
    pub versions: IndexMap<String, String>,
}

impl ReleaseRecord {
    pub const FILE_NAME: &str = "release.toml";

    pub fn read(path: &Path) -> Result<Option<Self>> {
        if !path.exists() {
            return Ok(None);
        }

        let text = std::fs::read_to_string(path)?;

        Self::parse(&text, &path.display().to_string()).map(Some)
    }

    pub fn parse(text: &str, origin: &str) -> Result<Self> {
        toml::from_str(text).with_context(|| format!("parsing {origin}"))
    }

    pub fn render(&self) -> Result<String> {
        let header =
            "# Versions at the last release; its commit is the base for the next release.\n\n";

        Ok(format!("{header}{}", toml::to_string(self)?))
    }
}
