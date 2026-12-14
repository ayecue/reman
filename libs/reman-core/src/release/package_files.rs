use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use reman_es_core::PathExt;

/// The package files of `release publish --packages <folder>`, by the name packing gives them.
pub struct PackageFileFolder {
    path: PathBuf,
    files: BTreeMap<String, PathBuf>,
}

impl PackageFileFolder {
    pub fn read(path: &Path) -> Result<Self> {
        let path = std::path::absolute(path)?.normalize();
        let mut files = BTreeMap::new();

        for directory_entry in
            std::fs::read_dir(&path).with_context(|| format!("reading {}", path.display()))?
        {
            let directory_entry =
                directory_entry.with_context(|| format!("reading {}", path.display()))?;

            if directory_entry.file_type()?.is_file() {
                files.insert(
                    directory_entry.file_name().to_string_lossy().into_owned(),
                    directory_entry.path(),
                );
            }
        }

        Ok(PackageFileFolder { path, files })
    }

    /// The file of each name, `None` where the folder has none; every file of the folder must match a name.
    pub fn assign(&self, names: &[Option<String>]) -> Result<Vec<Option<PathBuf>>> {
        if let Some(stray) = self
            .files
            .keys()
            .find(|file| !names.iter().flatten().any(|name| name == *file))
        {
            bail!(
                "{} in {} is no file of a released package: remove it, or publish from another folder",
                stray,
                self.path.display()
            );
        }

        Ok(names
            .iter()
            .map(|name| name.as_ref().and_then(|name| self.files.get(name).cloned()))
            .collect())
    }
}
