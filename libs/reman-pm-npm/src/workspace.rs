use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{FileTree, GlobMatcher, Package, PathExt, Target};
use reman_es_typescript::PackageJson;
use serde_json::Value;

pub struct NpmWorkspace {
    folder: PathBuf,
    members: GlobMatcher,
}

impl NpmWorkspace {
    pub fn read(root: &Path, folder: &Path) -> Result<Self> {
        let manifest = PackageJson::read(root, folder)?;
        let patterns = match manifest.field("workspaces") {
            Some(Value::Array(patterns)) => patterns,
            Some(Value::Object(table)) => table
                .get("packages")
                .and_then(Value::as_array)
                .context("`workspaces` without `packages`")?,
            _ => anyhow::bail!(
                "{} has no `workspaces`",
                folder.join(PackageJson::FILE_NAME).to_slash()
            ),
        };

        Ok(NpmWorkspace {
            folder: folder.to_owned(),
            members: GlobMatcher::new(
                patterns
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|pattern| pattern.trim_end_matches('/')),
            )?,
        })
    }

    /// npm links a dependency to the workspace's package of its name, whatever its version range.
    pub fn find_packages(&self, tree: &FileTree<'_>) -> Result<Vec<Package>> {
        let mut manifests = Vec::new();

        for file in tree.files(&self.folder, |path| {
            path.file_name()
                .is_some_and(|name| name == PackageJson::FILE_NAME)
        }) {
            let folder = file.parent().unwrap_or(Path::new("")).to_path_buf();
            let inside = folder
                .strip_prefix(&self.folder)
                .unwrap_or(&folder)
                .to_slash();

            if !inside.is_empty() && self.members.matches(&inside) {
                manifests.push(PackageJson::read(tree.root(), &folder)?);
            }
        }

        let names = manifests
            .iter()
            .filter_map(|manifest| manifest.name().map(str::to_owned))
            .collect::<BTreeSet<_>>();

        Ok(manifests
            .into_iter()
            .filter_map(|manifest| {
                manifest.into_package(|name, _| {
                    names.contains(name).then(|| Target::Name(name.to_owned()))
                })
            })
            .collect())
    }
}
