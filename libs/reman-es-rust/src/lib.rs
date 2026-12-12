mod environment;
mod manifest;
mod versions;

use anyhow::Result;
pub use environment::Environment;
pub use manifest::CargoManifest;
use reman_es_core::{DefaultTaskTable, Ecosystem, FileEditor, VersionChange, VersionScheme};
use versions::ManifestTable;

pub struct Rust;

impl Ecosystem for Rust {
    fn name(&self) -> &str {
        "rust"
    }

    fn prefix(&self) -> &str {
        "rs"
    }

    fn version_scheme(&self) -> &dyn VersionScheme {
        self
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        DefaultTaskTable::parse(include_str!("tasks.toml"))
    }
}

impl VersionScheme for Rust {
    fn write_versions(
        &self,
        changes: &[VersionChange<'_>],
        edits: &mut dyn FileEditor,
    ) -> Result<()> {
        ManifestTable::new(edits).write_versions(changes)
    }
}
