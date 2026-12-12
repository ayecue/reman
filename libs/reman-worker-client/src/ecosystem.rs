use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use reman_es_core::{
    DefaultTaskTable, Ecosystem, FileEditor, FileTree, Package, PackageDiscovery, PathExt,
    SlashPath, VersionChange, VersionScheme, VersionSource,
};
use reman_worker_protocol::client::{
    CheckOptions, CreateLockCommand, CreateVersionFile, Discovery, FindWorkspaces, Options,
    ReadPackages, ReadVersionStates, WriteVersions,
};

use super::description::EcosystemEntry;
use super::process::WorkerProcess;

pub struct RemoteEcosystem {
    process: Arc<WorkerProcess>,
    entry: EcosystemEntry,
    cache: Mutex<VersionStateCache>,
}

/// The worker reads the version states of a workspace's packages in one call.
#[derive(Default)]
struct VersionStateCache {
    workspaces: Vec<Vec<Package>>,
    states: BTreeMap<PathBuf, (bool, Vec<String>)>,
}

impl RemoteEcosystem {
    pub fn new(process: Arc<WorkerProcess>, entry: EcosystemEntry) -> Self {
        RemoteEcosystem {
            process,
            entry,
            cache: Mutex::new(VersionStateCache::default()),
        }
    }

    fn version_state(&self, package: &Package) -> Result<(bool, Vec<String>)> {
        let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());

        if let Some(state) = cache.states.get(&package.path) {
            return Ok(state.clone());
        }

        let packages = cache
            .workspaces
            .iter()
            .find(|packages| packages.iter().any(|other| other.path == package.path))
            .cloned()
            .unwrap_or_else(|| vec![package.clone()]);
        let states = self
            .process
            .call(
                "ReadVersionStates",
                ReadVersionStates {
                    ecosystem: self.entry.name.clone().into(),
                    packages: packages
                        .iter()
                        .map(reman_worker_protocol::client::Package::from_package)
                        .collect::<Vec<_>>()
                        .into(),
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))?;

        for (package, state) in packages.iter().zip(states) {
            cache
                .states
                .insert(package.path.clone(), (state.open, state.imports));
        }

        cache
            .states
            .get(&package.path)
            .cloned()
            .context("the worker sent no version state of the package")
    }

    fn options(options: &toml::Table) -> Result<Options> {
        Ok(Options {
            text: toml::to_string(options)?,
        })
    }
}

impl Ecosystem for RemoteEcosystem {
    fn name(&self) -> &str {
        &self.entry.name
    }

    fn prefix(&self) -> &str {
        &self.entry.prefix
    }

    fn version_scheme(&self) -> &dyn VersionScheme {
        self
    }

    fn discovery(&self) -> Option<&dyn PackageDiscovery> {
        self.entry
            .discovery
            .then_some(self as &dyn PackageDiscovery)
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        Ok(self.entry.task_defaults.clone())
    }

    fn check_options(&self, options: &toml::Table) -> Result<()> {
        let problem = self
            .process
            .call(
                "CheckOptions",
                CheckOptions {
                    ecosystem: self.entry.name.clone().into(),
                    options: Self::options(options)?,
                },
            )?
            .unwrap_or_else(|never| match never {});

        if let Some(problem) = problem {
            bail!("{problem}");
        }

        Ok(())
    }
}

impl PackageDiscovery for RemoteEcosystem {
    fn find_workspaces(&self, tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let message = FindWorkspaces {
            discovery: Discovery::Ecosystem {
                name: self.entry.name.clone(),
            },
            build_folders: tree.build_folders().to_vec().into(),
            files: files
                .iter()
                .map(|file| file.to_slash())
                .collect::<Vec<_>>()
                .into(),
        };

        Ok(self
            .process
            .call("FindWorkspaces", message)?
            .map_err(|failure| self.process.convert_failure(failure))?
            .into_iter()
            .map(|path| path.to_native_path())
            .collect())
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        let packages = self
            .process
            .call(
                "ReadPackages",
                ReadPackages {
                    discovery: Discovery::Ecosystem {
                        name: self.entry.name.clone(),
                    },
                    build_folders: tree.build_folders().to_vec().into(),
                    workspace: workspace.to_slash().into(),
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))?
            .into_iter()
            .map(reman_worker_protocol::client::Package::into_package)
            .collect::<Vec<_>>();

        self.cache
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .workspaces
            .push(packages.clone());

        Ok(packages)
    }
}

impl VersionScheme for RemoteEcosystem {
    fn source(&self) -> VersionSource {
        self.entry.version_source
    }

    fn write_versions(
        &self,
        changes: &[VersionChange<'_>],
        edits: &mut dyn FileEditor,
    ) -> Result<()> {
        let writes = self
            .process
            .call(
                "WriteVersions",
                WriteVersions {
                    ecosystem: self.entry.name.clone().into(),
                    build_folders: edits.tree().build_folders().to_vec().into(),
                    changes: changes
                        .iter()
                        .map(reman_worker_protocol::client::VersionChange::from_change)
                        .collect::<Vec<_>>()
                        .into(),
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))?;

        for write in writes {
            edits.write(&write.path.to_native_path(), write.text);
        }

        Ok(())
    }

    fn has_open_version(&self, _root: &Path, package: &Package) -> Result<bool> {
        Ok(self.version_state(package)?.0)
    }

    fn read_imports(&self, _root: &Path, package: &Package) -> Result<Vec<String>> {
        Ok(self.version_state(package)?.1)
    }

    fn lock_command(&self, options: &toml::Table, folders: &str) -> Result<String> {
        self.process
            .call(
                "CreateLockCommand",
                CreateLockCommand {
                    ecosystem: self.entry.name.clone().into(),
                    options: Self::options(options)?,
                    folders: folders.to_owned().into(),
                },
            )?
            .map_err(|failure| self.process.convert_failure(failure))
    }

    fn version_file(&self, _root: &Path, package: &Package) -> Result<Option<(PathBuf, String)>> {
        let message = CreateVersionFile {
            ecosystem: self.entry.name.clone().into(),
            package: reman_worker_protocol::client::Package::from_package(package),
        };

        Ok(self
            .process
            .call("CreateVersionFile", message)?
            .map_err(|failure| self.process.convert_failure(failure))?
            .map(|write| (write.path.to_native_path(), write.text)))
    }
}
