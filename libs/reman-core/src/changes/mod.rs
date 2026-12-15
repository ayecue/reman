//! Change files have YAML project levels between `---` lines, followed by their note.

mod folder;
mod history;
mod level;
mod record;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
pub use folder::ChangeFolder;
use gray_matter::engine::YAML;
use gray_matter::{Matter, Pod};
pub(crate) use history::ReleaseHistory;
use indexmap::IndexMap;
pub use level::Level;
pub use record::ReleaseRecord;
use reman_es_core::PathExt;

#[derive(Clone, Debug)]
pub struct ChangeFile {
    pub path: PathBuf,
    pub levels: IndexMap<String, Level>,
    pub note: String,
}

impl ChangeFile {
    pub fn parse(path: &Path, text: &str) -> Result<Self> {
        let entity = Matter::<YAML>::new()
            .parse::<Pod>(text)
            .map_err(|error| anyhow!("{}: {error}", path.to_slash()))?;

        if entity.data.is_none() {
            bail!(
                "{}: a change file starts with its projects between `---` lines",
                path.to_slash()
            );
        }

        let levels: IndexMap<String, Level> = serde_yaml_ng::from_str(&entity.matter)
            .with_context(|| format!("{}: the project list", path.to_slash()))?;
        let note = entity.content.trim().to_owned();

        if levels.is_empty() {
            bail!("{}: names no project", path.to_slash());
        }

        if note.is_empty() && levels.values().any(|level| *level != Level::None) {
            bail!("{}: a change that releases needs a note", path.to_slash());
        }

        Ok(ChangeFile {
            path: path.to_owned(),
            levels,
            note,
        })
    }

    pub fn render(levels: &IndexMap<String, Level>, note: &str) -> Result<String> {
        Ok(format!(
            "---\n{}---\n\n{}\n",
            serde_yaml_ng::to_string(levels)?,
            note.trim()
        ))
    }
}
