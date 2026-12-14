use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use anyhow::Result;
use cargo_lock::Lockfile;
use reman_pm_core::{LockChange, RegistryPackage};

pub struct CargoLock<'a> {
    text: &'a str,
}

impl<'a> CargoLock<'a> {
    pub const FILE_NAME: &str = "Cargo.lock";

    pub fn new(text: &'a str) -> Self {
        CargoLock { text }
    }

    pub fn replace_version(
        &self,
        name: &str,
        previous: &str,
        version: &str,
    ) -> Result<Option<String>> {
        let mut document: toml_edit::DocumentMut = self.text.parse()?;
        let Some(packages) = document
            .get_mut("package")
            .and_then(toml_edit::Item::as_array_of_tables_mut)
        else {
            return Ok(None);
        };
        let is = |package: &toml_edit::Table| {
            package.get("name").and_then(toml_edit::Item::as_str) == Some(name)
                && package.get("version").and_then(toml_edit::Item::as_str) == Some(previous)
        };
        // Registry package of the same name and version makes `name previous` in dependency lists ambiguous.
        let external_same_version = packages
            .iter()
            .any(|package| is(package) && package.contains_key("source"));
        let mut has_local_package = false;

        for package in packages.iter_mut() {
            if is(package) && !package.contains_key("source") {
                package["version"] = toml_edit::value(version);
                has_local_package = true;
            }

            if external_same_version {
                continue;
            }

            if let Some(dependencies) = package
                .get_mut("dependencies")
                .and_then(toml_edit::Item::as_array_mut)
            {
                let previous_dependency = format!("{name} {previous}");

                for dependency in dependencies.iter_mut() {
                    if dependency.as_str() == Some(previous_dependency.as_str()) {
                        let decor = dependency.decor().clone();

                        *dependency = format!("{name} {version}").into();
                        *dependency.decor_mut() = decor;
                    }
                }
            }
        }

        Ok(has_local_package.then(|| document.to_string()))
    }

    pub fn registry_packages(&self) -> Result<Vec<RegistryPackage>> {
        let lockfile = Lockfile::from_str(self.text)?;

        Ok(lockfile
            .packages
            .iter()
            .filter(|package| {
                package
                    .source
                    .as_ref()
                    .is_some_and(cargo_lock::SourceId::is_registry)
            })
            .map(|package| RegistryPackage {
                name: package.name.to_string(),
                version: package.version.clone(),
            })
            .collect())
    }

    pub fn collect_registry_dependents(
        &self,
        packages: &[(&str, String)],
        depth: usize,
    ) -> Result<Vec<RegistryPackage>> {
        let lockfile = Lockfile::from_str(self.text)?;
        let is_registry = |package: &cargo_lock::Package| {
            package
                .source
                .as_ref()
                .is_some_and(cargo_lock::SourceId::is_registry)
        };
        let mut selection: BTreeSet<(String, String)> = packages
            .iter()
            .map(|(name, version)| ((*name).to_owned(), version.clone()))
            .collect();

        for _ in 0..depth {
            let dependents: Vec<(String, String)> = lockfile
                .packages
                .iter()
                .filter(|package| is_registry(package))
                .map(|package| (package.name.to_string(), package.version.to_string()))
                .filter(|key| !selection.contains(key))
                .filter(|(name, version)| {
                    lockfile
                        .packages
                        .iter()
                        .find(|package| {
                            package.name.as_str() == name && package.version.to_string() == *version
                        })
                        .is_some_and(|package| {
                            package.dependencies.iter().any(|dependency| {
                                selection.contains(&(
                                    dependency.name.to_string(),
                                    dependency.version.to_string(),
                                ))
                            })
                        })
                })
                .collect();

            if dependents.is_empty() {
                break;
            }

            selection.extend(dependents);
        }

        selection
            .into_iter()
            .map(|(name, version)| {
                Ok(RegistryPackage {
                    name,
                    version: semver::Version::parse(&version)?,
                })
            })
            .collect()
    }

    pub fn find_changes(&self, after: &CargoLock<'_>) -> Result<Vec<LockChange>> {
        let before = LockGraph::parse(self.text)?;
        let after = LockGraph::parse(after.text)?;

        Ok(after
            .local_packages
            .keys()
            .filter(|name| before.closure(name) != after.closure(name))
            .map(|name| LockChange::Package(name.clone()))
            .collect())
    }
}

type PackageKey = (String, String, Option<String>);

struct LockGraph {
    dependencies: BTreeMap<PackageKey, Vec<PackageKey>>,
    local_packages: BTreeMap<String, PackageKey>,
}

impl LockGraph {
    fn parse(text: &str) -> Result<Self> {
        let lockfile = Lockfile::from_str(text)?;
        let key = |name: &cargo_lock::Name,
                   version: &cargo_lock::Version,
                   source: &Option<cargo_lock::SourceId>| {
            (
                name.to_string(),
                version.to_string(),
                source.as_ref().map(ToString::to_string),
            )
        };
        let mut dependencies = BTreeMap::new();
        let mut local_packages = BTreeMap::new();

        for package in &lockfile.packages {
            let package_key = key(&package.name, &package.version, &package.source);
            let edges = package
                .dependencies
                .iter()
                .map(|dependency| key(&dependency.name, &dependency.version, &dependency.source))
                .collect();

            if package.source.is_none() {
                local_packages.insert(package.name.to_string(), package_key.clone());
            }

            dependencies.insert(package_key, edges);
        }

        Ok(LockGraph {
            dependencies,
            local_packages,
        })
    }

    fn closure(&self, name: &str) -> BTreeSet<PackageKey> {
        let mut visits = BTreeSet::new();
        let mut external = BTreeSet::new();
        let mut stack = self
            .local_packages
            .get(name)
            .cloned()
            .into_iter()
            .collect::<Vec<_>>();

        while let Some(key) = stack.pop() {
            if !visits.insert(key.clone()) {
                continue;
            }

            if key.2.is_some() {
                external.insert(key.clone());
            }

            stack.extend(self.dependencies.get(&key).into_iter().flatten().cloned());
        }

        external
    }
}
