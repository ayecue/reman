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
        let header = "# Versions at the last release; a project's changes count from the release that set its version or consumed a change file naming it.\n\n";

        Ok(format!("{header}{}", toml::to_string(self)?))
    }
}
