use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use reman_es_core::{FileTree, GlobMatcher, Package, PathExt};
use reman_es_rust::{CargoEnvironment, CargoManifest};
use toml::{Table, Value};

pub struct CargoWorkspace {
    folder: PathBuf,
    table: Table,
}

impl CargoWorkspace {
    pub fn read(root: &Path, folder: &Path) -> Result<Self> {
        let manifest = CargoManifest::read(root, folder)?;
        let Some(table) = manifest.workspace() else {
            bail!(
                "{} has no [workspace]",
                folder.join(CargoManifest::FILE_NAME).to_slash()
            );
        };

        Ok(CargoWorkspace {
            folder: folder.to_owned(),
            table: table.clone(),
        })
    }

    pub fn find_packages(&self, tree: &FileTree<'_>) -> Result<Vec<Package>> {
        let root = tree.root();
        let version = self
            .table
            .get("package")
            .and_then(|package| package.get("version"))
            .and_then(Value::as_str);
        let dependencies = self
            .table
            .get("dependencies")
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
        let patterns = self.read_patterns("members")?;
        let exclusions = self.read_patterns("exclude")?;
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

    fn read_patterns(&self, key: &str) -> Result<Vec<String>> {
        let Some(patterns) = self.table.get(key) else {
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
                self.folder.join(CargoManifest::FILE_NAME).to_slash()
            )
        })
    }
}
