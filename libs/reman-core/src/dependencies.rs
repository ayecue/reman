use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use indexmap::IndexMap;
use reman_es_core::{Command, PathExt};
use semver::Version;

use crate::language::Language;
use crate::package_manager::{LockUpdateRequest, PackageManager};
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
    pub command: Command,
}

pub struct DependencyVersionSet {
    drifts: Vec<VersionDrift>,
    managers: BTreeMap<PathBuf, Arc<PackageManager>>,
}

struct LockLag<'a> {
    packages: Vec<(&'a str, String)>,
}

pub type LockUpdater<'a> = &'a mut dyn FnMut(&LockUpdate) -> Result<bool>;

type CompatibilityKey = (u64, u64, u64);

impl DependencyVersionSet {
    /// Reads the lock files of each package manager in one call.
    pub fn read(repository: &Repository) -> Result<Self> {
        let mut packages: BTreeMap<(&str, String, CompatibilityKey), VersionDrift> =
            BTreeMap::new();
        let mut managers = BTreeMap::new();
        let mut manager_workspaces =
            IndexMap::<(&str, &str), (&Arc<PackageManager>, &Language, Vec<PathBuf>)>::new();

        for workspace in &repository.workspaces {
            let Some(manager) = workspace.lock_manager() else {
                continue;
            };

            manager_workspaces
                .entry((workspace.language.name(), manager.name()))
                .or_insert_with(|| (manager, &workspace.language, Vec::new()))
                .2
                .push(workspace.path.clone());
        }

        for (manager, language, workspaces) in manager_workspaces.into_values() {
            let locks = manager
                .list_lock_files(&workspaces)?
                .into_iter()
                .flatten()
                .filter(|lock| repository.root.join(lock).is_file())
                .collect::<Vec<_>>();
            let lock_packages = manager
                .read_registry_packages(&locks)
                .with_context(|| format!("reading the {} lock files", manager.name()))?;

            for (lock, lock_packages) in locks.into_iter().zip(lock_packages) {
                managers.insert(lock.clone(), Arc::clone(manager));

                for package in lock_packages {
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

    /// Requests the commands of each package manager's lock files in one call.
    pub fn create_updates(
        &self,
        names: &[String],
        depths: &BTreeMap<PathBuf, usize>,
    ) -> Result<Vec<LockUpdate>> {
        let mut groups = IndexMap::<&str, (&Arc<PackageManager>, Vec<LockUpdateRequest>)>::new();

        for (lock, LockLag { packages }) in self.find_lags(names) {
            let Some(manager) = self.managers.get(&lock) else {
                continue;
            };

            groups
                .entry(manager.name())
                .or_insert_with(|| (manager, Vec::new()))
                .1
                .push(LockUpdateRequest {
                    depth: depths.get(&lock).copied().unwrap_or_default(),
                    lock,
                    packages: packages
                        .into_iter()
                        .map(|(name, version)| (name.to_owned(), version))
                        .collect(),
                });
        }

        let mut updates = Vec::new();

        for (manager, requests) in groups.into_values() {
            let commands = manager.create_update_commands(&requests)?;

            for (request, command) in requests.into_iter().zip(commands) {
                if let Some(command) = command {
                    updates.push(LockUpdate {
                        workspace: request.lock.parent().map(PathBuf::from).unwrap_or_default(),
                        lock: request.lock,
                        packages: request.packages,
                        command,
                    });
                }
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
                let locks: Vec<String> = locks.iter().map(|lock| lock.to_slash()).collect();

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
        mut execute: Option<LockUpdater<'_>>,
        report: &mut dyn FnMut(&LockUpdate),
    ) -> Result<()> {
        for _ in 0..Self::ROUNDS {
            let versions = DependencyVersionSet::read(self.repository)?;
            let updates = versions.create_updates(&self.names, &self.depths)?;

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
                        update.command.format(),
                        update.command.describe_folder()
                    );
                }
            }

            let versions_after = DependencyVersionSet::read(self.repository)?;
            let after = versions_after.find_lags(&self.names);

            for update in &updates {
                let has_version_lag = after.get(&update.lock).is_some_and(|lag| {
                    lag.packages.iter().any(|(name, version)| {
                        update
                            .packages
                            .iter()
                            .any(|(other, previous)| other == name && previous == version)
                    })
                });

                if has_version_lag {
                    let depth = self.depths.entry(update.lock.clone()).or_default();

                    *depth = (*depth + 1).min(Self::MAX_DEPTH);
                }
            }
        }

        Ok(())
    }
}
