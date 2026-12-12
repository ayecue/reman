mod manifest;

use anyhow::{Context, Result};
pub use manifest::PackageJson;
use reman_es_core::{
    DefaultTaskTable, Ecosystem, FileEditor, PathExt, VersionChange, VersionScheme,
};

pub struct Typescript;

impl Ecosystem for Typescript {
    fn name(&self) -> &str {
        "typescript"
    }

    fn prefix(&self) -> &str {
        "ts"
    }

    fn version_scheme(&self) -> &dyn VersionScheme {
        self
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        DefaultTaskTable::parse(include_str!("tasks.toml"))
    }
}

impl VersionScheme for Typescript {
    fn write_versions(
        &self,
        changes: &[VersionChange<'_>],
        edits: &mut dyn FileEditor,
    ) -> Result<()> {
        for change in changes {
            let manifest = change.package.path.join(PackageJson::FILE_NAME);
            let text = edits
                .read(&manifest)?
                .with_context(|| format!("{} is missing", manifest.to_slash()))?;
            let text = PackageJson::replace_version(&text, change.previous, change.version)
                .with_context(|| manifest.to_slash())?;

            edits.write(&manifest, text);
        }

        Ok(())
    }
}
