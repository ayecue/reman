use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{FileTree, GlobMatcher, Package, PathExt, Target};
use reman_es_typescript::PackageJson;
use serde_json::Value;

pub struct NpmWorkspace {
    folder: PathBuf,
    /// The patterns of `workspaces`; a package without them is a workspace of its own.
    members: Option<GlobMatcher>,
}

impl NpmWorkspace {
    pub fn read(root: &Path, folder: &Path) -> Result<Self> {
        let manifest = PackageJson::read(root, folder)?;
        let patterns = match manifest.field("workspaces") {
            Some(Value::Array(patterns)) => Some(patterns),
            Some(Value::Object(workspaces)) => Some(
                workspaces
                    .get("packages")
                    .and_then(Value::as_array)
                    .context("`workspaces` without `packages`")?,
            ),
            Some(_) => anyhow::bail!(
                "{}: `workspaces` must be a list or name `packages`",
                folder.join(PackageJson::FILE_NAME).to_slash()
            ),
            None if manifest.name().is_some() => None,
            None => anyhow::bail!(
                "{} has neither `workspaces` nor `name`",
                folder.join(PackageJson::FILE_NAME).to_slash()
            ),
        };
        let members = patterns
            .map(|patterns| {
                GlobMatcher::new(
                    patterns
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|pattern| pattern.trim_end_matches('/')),
                )
            })
            .transpose()?;

        Ok(NpmWorkspace {
            folder: folder.to_owned(),
            members,
        })
    }

    /// Packages below another package are excluded.
    pub fn find_folders(root: &Path, manifests: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let folders = manifests
            .iter()
            .map(|manifest| manifest.parent().unwrap_or(Path::new("")).to_path_buf())
            .collect::<BTreeSet<_>>();
        let mut workspaces = Vec::new();

        for folder in &folders {
            let manifest = PackageJson::read(root, folder)?;
            let is_workspace = manifest.field("workspaces").is_some()
                || (manifest.name().is_some()
                    && !folder
                        .ancestors()
                        .skip(1)
                        .any(|ancestor| folders.contains(ancestor)));

            if is_workspace {
                workspaces.push(folder.clone());
            }
        }

        Ok(workspaces)
    }

    /// npm links a dependency to the workspace's package of its name, whatever its version range.
    pub fn find_packages(&self, tree: &FileTree<'_>) -> Result<Vec<Package>> {
        let Some(members) = &self.members else {
            return Ok(PackageJson::read(tree.root(), &self.folder)?
                .into_package(|_, _| None)
                .into_iter()
                .collect());
        };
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

            if !inside.is_empty() && members.matches(&inside) {
                manifests.push(PackageJson::read(tree.root(), &folder)?);
            }
        }

        let workspace_package_names = manifests
            .iter()
            .filter_map(|manifest| manifest.name().map(str::to_owned))
            .collect::<BTreeSet<_>>();

        Ok(manifests
            .into_iter()
            .filter_map(|manifest| {
                manifest.into_package(|name, _| {
                    workspace_package_names
                        .contains(name)
                        .then(|| Target::Name(name.to_owned()))
                })
            })
            .collect())
    }
}
