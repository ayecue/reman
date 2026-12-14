use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use reman_es_core::{FileTree, GlobMatcher, Package, PathExt};
use reman_es_rust::{CargoEnvironment, CargoManifest};
use toml::{Table, Value};

pub struct CargoWorkspace {
    folder: PathBuf,
    /// A package without a `[workspace]` is a workspace of its own, as Cargo treats it.
    workspace: Option<Table>,
}

impl CargoWorkspace {
    pub fn read(root: &Path, folder: &Path) -> Result<Self> {
        let manifest = CargoManifest::read(root, folder)?;
        let workspace = manifest.workspace().cloned();

        if workspace.is_none() && manifest.name()?.is_none() {
            bail!(
                "{} has neither [workspace] nor [package]",
                folder.join(CargoManifest::FILE_NAME).to_slash()
            );
        }

        Ok(CargoWorkspace {
            folder: folder.to_owned(),
            workspace,
        })
    }

    /// Packages below another package, such as test fixtures, are excluded.
    pub fn find_folders(root: &Path, manifests: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let folders = manifests
            .iter()
            .map(|manifest| manifest.parent().unwrap_or(Path::new("")).to_path_buf())
            .collect::<BTreeSet<_>>();
        let mut workspaces = Vec::new();

        for folder in &folders {
            let manifest = CargoManifest::read(root, folder)?;
            let is_workspace = manifest.workspace().is_some()
                || (manifest.name()?.is_some()
                    && !manifest.names_workspace()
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

    pub fn find_packages(&self, tree: &FileTree<'_>) -> Result<Vec<Package>> {
        let root = tree.root();
        let version = self
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.get("package"))
            .and_then(|package| package.get("version"))
            .and_then(Value::as_str);
        let dependencies = self
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.get("dependencies"))
            .and_then(Value::as_table)
            .cloned()
            .unwrap_or_default();
        let environment = CargoEnvironment::load(root)?;
        let mut packages = Vec::new();

        for member in self.members(tree)? {
            let manifest = CargoManifest::read(root, &member)?;

            let Some(name) = manifest.name()? else {
                continue;
            };

            packages.push(Package {
                name: name.to_owned(),
                version: manifest.version(version),
                version_group: manifest.inherits_version().then(|| {
                    format!(
                        "{} [workspace.package] version",
                        self.folder.join(CargoManifest::FILE_NAME).to_slash()
                    )
                }),
                dependencies: manifest.dependencies(&self.folder, &dependencies),
                references: environment.find_source_references(tree, &member)?,
                is_private: manifest.is_private(),
                binary: manifest.has_binary(root),
                library: manifest.has_library(root),
                path: member,
            });
        }

        Ok(packages)
    }

    fn members(&self, tree: &FileTree<'_>) -> Result<Vec<PathBuf>> {
        let Some(workspace) = &self.workspace else {
            return Ok(vec![self.folder.clone()]);
        };
        let patterns = Self::read_patterns(workspace, &self.folder, "members")?;
        let exclusions = Self::read_patterns(workspace, &self.folder, "exclude")?;
        let globs = GlobMatcher::new(patterns.iter().map(|pattern| pattern.trim_end_matches('/')))?;
        let mut members = BTreeSet::new();

        if patterns.iter().any(|pattern| pattern == ".") {
            members.insert(self.folder.clone());
        }

        let manifests = tree.files(&self.folder, |path| {
            path.file_name()
                .is_some_and(|name| name == CargoManifest::FILE_NAME)
        });

        for manifest in manifests {
            let folder = manifest.parent().unwrap_or(Path::new("")).to_path_buf();
            let Ok(inside) = folder.strip_prefix(&self.folder) else {
                continue;
            };
            let inside = inside.to_slash();

            if !inside.is_empty() && globs.matches(&inside) && !exclusions.contains(&inside) {
                members.insert(folder);
            }
        }

        Ok(members.into_iter().collect())
    }

    fn read_patterns(workspace: &Table, folder: &Path, key: &str) -> Result<Vec<String>> {
        let Some(patterns) = workspace.get(key) else {
            return Ok(Vec::new());
        };
        let patterns = patterns.as_array().and_then(|patterns| {
            patterns
                .iter()
                .map(|pattern| pattern.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
        });

        patterns.with_context(|| {
            format!(
                "`{}`: `[workspace] {key}` must be a list of strings",
                folder.join(CargoManifest::FILE_NAME).to_slash()
            )
        })
    }
}
