use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use indexmap::IndexMap;
use reman_es_core::{FileEditor, PathExt, VersionChange};
use toml_edit::{DocumentMut, Item, TableLike, Value};

use super::CargoManifest;

pub struct ManifestTable<'a> {
    edits: &'a mut dyn FileEditor,
    documents: IndexMap<PathBuf, (String, DocumentMut)>,
}

struct Requirement {
    operator: &'static str,
    precision: usize,
}

impl<'a> ManifestTable<'a> {
    const DEPENDENCY_TABLES: [&str; 3] = ["dependencies", "build-dependencies", "dev-dependencies"];

    pub fn new(edits: &'a mut dyn FileEditor) -> Self {
        ManifestTable {
            edits,
            documents: IndexMap::new(),
        }
    }

    pub fn write_versions(mut self, changes: &[VersionChange<'_>]) -> Result<()> {
        let mut version_groups = IndexMap::<PathBuf, Vec<&VersionChange<'_>>>::new();

        for change in changes {
            let manifest = change.package.path.join(CargoManifest::FILE_NAME);
            let document = self.document(&manifest)?;

            if Self::uses_workspace_version(&document["package"]["version"]) {
                let workspace = self.find_workspace(&change.package.path)?;

                version_groups.entry(workspace).or_default().push(change);
            } else {
                document["package"]["version"] = toml_edit::value(change.version);
            }
        }

        for (workspace, changes) in version_groups {
            let version = changes[0].version;

            if let Some(mismatch) = changes.iter().find(|change| change.version != version) {
                bail!(
                    "{} and {} inherit `[workspace.package] version` of {} but would release as {version} and {}",
                    changes[0].package.name,
                    mismatch.package.name,
                    workspace.to_slash(),
                    mismatch.version
                );
            }

            let document = self.document(&workspace)?;
            let package = &mut document["workspace"]["package"];

            if package.get("version").is_none() {
                bail!(
                    "{} has no `[workspace.package] version` for {}",
                    workspace.to_slash(),
                    changes[0].package.name
                );
            }

            package["version"] = toml_edit::value(version);
        }

        for manifest in Self::find_manifests(self.edits, changes) {
            self.write_requirements(&manifest, changes)?;
        }

        for (path, (text, document)) in self.documents {
            let update = document.to_string();

            if update != text {
                self.edits.write(&path, update);
            }
        }

        Ok(())
    }

    fn document(&mut self, path: &Path) -> Result<&mut DocumentMut> {
        if !self.documents.contains_key(path) {
            let text = self
                .edits
                .read(path)?
                .with_context(|| format!("{} is missing", path.to_slash()))?;
            let document = text
                .parse()
                .with_context(|| format!("parsing {}", path.to_slash()))?;

            self.documents.insert(path.to_owned(), (text, document));
        }

        Ok(&mut self.documents[path].1)
    }

    fn uses_workspace_version(version: &Item) -> bool {
        version.get("workspace").and_then(Item::as_bool) == Some(true)
    }

    /// The nearest manifest with `[workspace]` at or above the crate, as Cargo finds it.
    fn find_workspace(&mut self, package: &Path) -> Result<PathBuf> {
        let mut folder = package.to_owned();

        loop {
            let manifest = folder.join(CargoManifest::FILE_NAME);

            if self.edits.read(&manifest)?.is_some()
                && self.document(&manifest)?.get("workspace").is_some()
            {
                return Ok(manifest);
            }

            if !folder.pop() {
                bail!(
                    "{} inherits a version without a workspace",
                    package.to_slash()
                );
            }
        }
    }

    fn find_manifests(edits: &dyn FileEditor, changes: &[VersionChange<'_>]) -> BTreeSet<PathBuf> {
        let tree = edits.tree();
        let is_manifest = |path: &Path| {
            path.file_name()
                .is_some_and(|name| name == CargoManifest::FILE_NAME)
        };

        changes
            .iter()
            .flat_map(|change| change.workspaces)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .flat_map(|workspace| tree.files(workspace, is_manifest))
            .collect()
    }

    fn write_requirements(&mut self, manifest: &Path, changes: &[VersionChange<'_>]) -> Result<()> {
        let folder = manifest.parent().unwrap_or(Path::new("")).to_owned();
        let document = self.document(manifest)?;
        let mut dependency_tables = Vec::<&mut dyn TableLike>::new();

        for (section, section_item) in document.iter_mut() {
            match section.get() {
                "workspace" => dependency_tables.extend(
                    section_item
                        .get_mut("dependencies")
                        .and_then(Item::as_table_like_mut),
                ),
                "target" => {
                    let targets = section_item
                        .as_table_like_mut()
                        .into_iter()
                        .flat_map(TableLike::iter_mut)
                        .filter_map(|(_, target)| target.as_table_like_mut());

                    for target in targets {
                        dependency_tables.extend(target.iter_mut().filter_map(
                            |(key, dependency_table)| {
                                Self::DEPENDENCY_TABLES
                                    .contains(&key.get())
                                    .then(|| dependency_table.as_table_like_mut())
                                    .flatten()
                            },
                        ));
                    }
                }
                section if Self::DEPENDENCY_TABLES.contains(&section) => {
                    dependency_tables.extend(section_item.as_table_like_mut());
                }
                _ => {}
            }
        }

        for dependency_table in dependency_tables {
            for (dependency_key, dependency) in dependency_table.iter_mut() {
                let Some(dependency) = dependency.as_table_like_mut() else {
                    continue;
                };
                let package_name = dependency
                    .get("package")
                    .and_then(Item::as_str)
                    .unwrap_or(dependency_key.get())
                    .to_owned();
                let Some(relative_path) = dependency.get("path").and_then(Item::as_str) else {
                    continue;
                };
                let dependency_path = folder.join(relative_path).normalize();
                let Some(change) = changes.iter().find(|change| {
                    change.package.name == package_name && change.package.path == dependency_path
                }) else {
                    continue;
                };
                let Some(version_value) =
                    dependency.get_mut("version").and_then(Item::as_value_mut)
                else {
                    continue;
                };
                let Some(specifier) = version_value.as_str() else {
                    continue;
                };
                let specifier = Requirement::replace_version(specifier, change.version)
                    .with_context(|| {
                        format!(
                            "{}: the requirement of `{package_name}`",
                            manifest.to_slash()
                        )
                    })?;
                let decor = version_value.decor().clone();

                *version_value = Value::from(specifier);
                *version_value.decor_mut() = decor;
            }
        }

        Ok(())
    }
}

impl Requirement {
    const OPERATORS: [&str; 5] = [">=", "=", "^", "~", ""];

    /// Preserves the operator and precision of a single-comparator requirement.
    fn replace_version(specifier: &str, version: &str) -> Result<String> {
        let Some(requirement) = Self::parse(specifier) else {
            let range = semver::VersionReq::parse(specifier)?;

            if !range.matches(&semver::Version::parse(version)?) {
                bail!(
                    "`{specifier}` doesn't accept {version}; reman updates single-version requirements only"
                );
            }

            return Ok(specifier.to_owned());
        };
        let version = semver::Version::parse(version)?;
        let core = [version.major, version.minor, version.patch]
            .iter()
            .take(requirement.precision)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(".");
        let suffix = if requirement.precision == 3 && !version.pre.is_empty() {
            format!("-{}", version.pre)
        } else {
            String::new()
        };

        Ok(format!("{}{core}{suffix}", requirement.operator))
    }

    fn parse(specifier: &str) -> Option<Self> {
        let specifier = specifier.trim();
        let operator = Self::OPERATORS
            .into_iter()
            .find(|operator| specifier.starts_with(operator))?;
        let version = specifier[operator.len()..].trim();
        let core = version.split(['-', '+']).next()?;
        let components = core.split('.').collect::<Vec<_>>();
        let is_numeric = |component: &&str| {
            !component.is_empty() && component.bytes().all(|byte| byte.is_ascii_digit())
        };

        if !(1..=3).contains(&components.len())
            || !components.iter().all(is_numeric)
            || (version != core && components.len() != 3)
        {
            return None;
        }

        Some(Requirement {
            operator,
            precision: components.len(),
        })
    }
}
