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
use pulldown_cmark::{Event, Parser, Tag};
pub use record::ReleaseRecord;
use reman_es_core::PathExt;

#[derive(Clone, Debug)]
pub struct ChangeFile {
    pub path: PathBuf,
    pub levels: IndexMap<String, Level>,
    pub note: String,
}

impl ChangeFile {
    const TITLE_LIMIT: usize = 100;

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

    /// The first paragraph of the note, on one line.
    pub fn title(&self) -> Option<String> {
        let (event, span) = Parser::new(&self.note).into_offset_iter().next()?;

        matches!(event, Event::Start(Tag::Paragraph)).then(|| {
            self.note[span]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    /// For pending files only: the ones earlier releases consumed may lack a short title.
    pub fn check_title(&self) -> Result<()> {
        if self.levels.values().all(|level| *level == Level::None) {
            return Ok(());
        }

        let Some(title) = self.title() else {
            bail!(
                "{}: the note starts with its title, a paragraph of its own",
                self.path.to_slash()
            );
        };
        let length = title.chars().count();

        if length > Self::TITLE_LIMIT {
            bail!(
                "{}: the first paragraph of the note is its title, which the changelogs of dependents repeat: shorten it from {length} to at most {} characters and put the details after a blank line",
                self.path.to_slash(),
                Self::TITLE_LIMIT
            );
        }

        Ok(())
    }

    pub fn render(levels: &IndexMap<String, Level>, note: &str) -> Result<String> {
        Ok(format!(
            "---\n{}---\n\n{}\n",
            serde_yaml_ng::to_string(levels)?,
            note.trim()
        ))
    }
}
