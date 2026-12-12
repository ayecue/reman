use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use reman_pm_core::PackageManager;
use semver::Version;

use crate::language::Language;
use crate::repository::Repository;

#[derive(Debug)]
pub struct VersionDrift {
    pub language: Language,
    pub name: String,
    pub versions: BTreeMap<Version, Vec<PathBuf>>,
}

#[derive(Debug)]
pub struct LockUpdate {
    pub workspace: PathBuf,
    pub lock: PathBuf,
    pub packages: Vec<(String, String)>,
    pub arguments: Vec<String>,
}

pub struct DependencyVersionTable {
    drifts: Vec<VersionDrift>,
    managers: BTreeMap<PathBuf, Arc<dyn PackageManager>>,
}

struct LockLag<'a> {
    packages: Vec<(&'a str, String)>,
}

pub type LockCommand<'a> = &'a mut dyn FnMut(&LockUpdate) -> Result<bool>;

type CompatibilityKey = (u64, u64, u64);

impl DependencyVersionTable {
    pub fn read(repository: &Repository) -> Result<Self> {
        let mut packages: BTreeMap<(&str, String, CompatibilityKey), VersionDrift> =
            BTreeMap::new();
        let mut managers = BTreeMap::new();

        for workspace in &repository.workspaces {
            let (Some(manager), Some(files)) =
                (&workspace.package_manager, workspace.lock_file_handler())
            else {
                continue;
            };
            let language = &workspace.language;

            for lock in files.lock_files(&workspace.path)? {
                let path = repository.root.join(&lock);

                if !path.is_file() {
                    continue;
                }

                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", lock.display()))?;

                managers.insert(lock.clone(), Arc::clone(manager));

                for package in files
                    .parse_registry_packages(&text)
                    .with_context(|| format!("parsing {}", lock.display()))?
                {
                    let key = Self::to_compatibility_key(&package.version);
                    let drift = packages
                        .entry((language.name(), package.name.clone(), key))
                        .or_insert_with(|| VersionDrift {
                            language: language.clone(),
                            name: package.name,
                            versions: BTreeMap::new(),
                        });
                    let locks = drift.versions.entry(package.version).or_default();

                    if !locks.contains(&lock) {
                        locks.push(lock.clone());
                    }
                }
            }
        }

        Ok(Self {
            drifts: packages
                .into_values()
                .filter(|drift| drift.versions.len() > 1)
                .collect(),
            managers,
        })
    }

    #[must_use]
    pub fn drifts(&self) -> &[VersionDrift] {
        &self.drifts
    }

    pub fn create_updates(
        &self,
        root: &Path,
        names: &[String],
        depths: &BTreeMap<PathBuf, usize>,
    ) -> Result<Vec<LockUpdate>> {
        let mut updates = Vec::new();

        for (lock, LockLag { packages }) in self.find_lags(names) {
            let Some(files) = self
                .managers
                .get(&lock)
                .and_then(|manager| manager.lock_file_handler())
            else {
                continue;
            };
            let text = std::fs::read_to_string(root.join(&lock))
                .with_context(|| format!("reading {}", lock.display()))?;
            let depth = depths.get(&lock).copied().unwrap_or_default();

            if let Some(arguments) = files.update_command(&text, &packages, depth)? {
                updates.push(LockUpdate {
                    workspace: lock.parent().map(PathBuf::from).unwrap_or_default(),
                    packages: packages
                        .into_iter()
                        .map(|(name, version)| (name.to_owned(), version))
                        .collect(),
                    lock,
                    arguments,
                });
            }
        }

        Ok(updates)
    }

    fn find_lags(&self, names: &[String]) -> BTreeMap<PathBuf, LockLag<'_>> {
        let mut lags: BTreeMap<PathBuf, LockLag<'_>> = BTreeMap::new();

        for drift in &self.drifts {
            if !names.is_empty() && !names.contains(&drift.name) {
                continue;
            }

            let Some(newest) = drift.versions.keys().next_back() else {
                continue;
            };

            for (version, locks) in drift
                .versions
                .iter()
                .filter(|(version, _)| *version != newest)
            {
                for lock in locks {
                    lags.entry(lock.clone())
                        .or_insert_with(|| LockLag {
                            packages: Vec::new(),
                        })
                        .packages
                        .push((&drift.name, version.to_string()));
                }
            }
        }

        lags
    }

    fn to_compatibility_key(version: &Version) -> CompatibilityKey {
        match (version.major, version.minor) {
            (0, 0) => (0, 0, version.patch),
            (0, minor) => (0, minor, 0),
            (major, _) => (major, 0, 0),
        }
    }
}

impl VersionDrift {
    #[must_use]
    pub fn describe_versions(&self) -> String {
        let versions: Vec<String> = self
            .versions
            .iter()
            .map(|(version, locks)| {
                let locks: Vec<String> = locks
                    .iter()
                    .map(|lock| lock.display().to_string())
                    .collect();

                format!("{version} ({})", locks.join(", "))
            })
            .collect();

        versions.join(", ")
    }
}

/// When an exact-version requirement blocks a package's update, the next round also moves its dependents.
pub struct DependencyUpdate<'a> {
    repository: &'a Repository,
    names: Vec<String>,
    depths: BTreeMap<PathBuf, usize>,
}

impl<'a> DependencyUpdate<'a> {
    const MAX_DEPTH: usize = 2;
    const ROUNDS: usize = 6;

    #[must_use]
    pub fn new(repository: &'a Repository, names: Vec<String>) -> Self {
        Self {
            repository,
            names,
            depths: BTreeMap::new(),
        }
    }

    pub fn run(
        &mut self,
        mut execute: Option<LockCommand<'_>>,
        report: &mut dyn FnMut(&LockUpdate),
    ) -> Result<()> {
        for _ in 0..Self::ROUNDS {
            let versions = DependencyVersionTable::read(self.repository)?;
            let updates =
                versions.create_updates(&self.repository.root, &self.names, &self.depths)?;

            if updates.is_empty() {
                return Ok(());
            }

            for update in &updates {
                report(update);
            }

            let Some(execute) = execute.as_mut() else {
                return Ok(());
            };

            for update in &updates {
                if !execute(update)? {
                    anyhow::bail!(
                        "`{}` failed in {}",
                        update.arguments.join(" "),
                        update.workspace.display()
                    );
                }
            }

            let versions_after = DependencyVersionTable::read(self.repository)?;
            let after = versions_after.find_lags(&self.names);

            for update in &updates {
                let has_blocked_package = after.get(&update.lock).is_some_and(|lag| {
                    lag.packages.iter().any(|(name, version)| {
                        update
                            .packages
                            .iter()
                            .any(|(other, previous)| other == name && previous == version)
                    })
                });

                if has_blocked_package {
                    let depth = self.depths.entry(update.lock.clone()).or_default();

                    *depth = (*depth + 1).min(Self::MAX_DEPTH);
                }
            }
        }

        Ok(())
    }
}
