use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use reman_es_core::{GlobMatcher, PathExt};

/// Files are keyed by their release asset name. Ignored files are included because assets are usually build output.
pub struct ReleaseAssetSet;

impl ReleaseAssetSet {
    const GLOB_CHARACTERS: [char; 4] = ['*', '?', '[', '{'];

    pub fn collect(root: &Path, patterns: &[String]) -> Result<BTreeMap<String, PathBuf>> {
        let mut assets = BTreeMap::<String, PathBuf>::new();

        for pattern in patterns {
            let matcher = GlobMatcher::new([pattern])?;
            let base = pattern
                .split('/')
                .take_while(|component| !component.contains(Self::GLOB_CHARACTERS))
                .collect::<PathBuf>();
            let base = if base.to_slash() == *pattern {
                base.parent().map(Path::to_path_buf).unwrap_or_default()
            } else {
                base
            };
            let mut has_match = false;

            for path in Self::list_files(root, &base)? {
                if !matcher.matches(&path) {
                    continue;
                }

                let name = path
                    .file_name()
                    .context("a matched file has a name")?
                    .to_string_lossy()
                    .into_owned();

                if let Some(other) = assets.get(&name).filter(|other| **other != path) {
                    bail!(
                        "the assets {} and {} have one name, {name}",
                        other.to_slash(),
                        path.to_slash()
                    );
                }

                assets.insert(name, path);
                has_match = true;
            }

            if !has_match {
                bail!("the asset pattern `{pattern}` matches no file");
            }
        }

        Ok(assets)
    }

    /// The files under `folder`, relative to `root`.
    fn list_files(root: &Path, folder: &Path) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        let mut folders = vec![folder.to_path_buf()];

        while let Some(folder) = folders.pop() {
            let Ok(directory_entries) = std::fs::read_dir(root.join(&folder)) else {
                continue;
            };

            for directory_entry in directory_entries {
                let directory_entry =
                    directory_entry.with_context(|| format!("reading {}", folder.to_slash()))?;
                let path = folder.join(directory_entry.file_name());

                if directory_entry.file_type()?.is_dir() {
                    folders.push(path);
                } else {
                    files.push(path);
                }
            }
        }

        files.sort();

        Ok(files)
    }
}
