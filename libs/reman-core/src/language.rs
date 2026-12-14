use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use reman_es_core::{Command, DefaultTaskTable, Package, PathExt, SlashPath, VersionSource};
use reman_protocol_client::ecosystem_client;
use reman_protocol_client::ecosystem_client::{
    CheckOptions, CreateLockCommand, CreateVersionFiles, FindWorkspaces, ReadPackages,
    ReadVersionStates, WriteVersions,
};
use reman_schema::reman::{self, FileWrite, Options};
use reman_worker_manager::{EcosystemDescription, WorkerManager};

use crate::edits::FileEditSet;
use crate::package_manager::PackageManager;
use crate::worker::WorkerHandle;

/// Languages compare by name.
#[derive(Clone)]
pub struct Language(Arc<LanguageDefinition>);

struct LanguageDefinition {
    name: String,
    prefix: String,
    version_source: VersionSource,
    discovery: bool,
    task_defaults: DefaultTaskTable,
    worker: WorkerHandle,
}

/// Whether a package's newest version can still change, and the packages its definition imports.
#[derive(Clone, Debug, Default)]
pub struct VersionState {
    pub open: bool,
    pub imports: Vec<String>,
}

pub struct LanguageRegistry {
    ecosystems: Vec<Language>,
    package_managers: Vec<Arc<PackageManager>>,
    build_folders: Vec<String>,
}

impl Language {
    pub fn new(description: &EcosystemDescription, worker: WorkerHandle) -> Result<Self> {
        Ok(Language(Arc::new(LanguageDefinition {
            name: description.name.clone(),
            prefix: description.prefix.clone(),
            version_source: match description.version_source {
                reman_worker_manager::VersionSource::Manifest => VersionSource::Manifest,
                reman_worker_manager::VersionSource::History => VersionSource::History,
            },
            discovery: description.discovery,
            task_defaults: DefaultTaskTable::parse(&description.task_defaults)
                .with_context(|| format!("the default tasks of {}", description.name))?,
            worker,
        })))
    }

    pub fn name(&self) -> &str {
        &self.0.name
    }

    pub fn prefix(&self) -> &str {
        &self.0.prefix
    }

    pub fn version_source(&self) -> VersionSource {
        self.0.version_source
    }

    /// Whether the ecosystem finds its own workspaces and packages, without a package manager.
    pub fn has_discovery(&self) -> bool {
        self.0.discovery
    }

    pub fn task_defaults(&self) -> &DefaultTaskTable {
        &self.0.task_defaults
    }

    pub fn check_options(&self, options: &toml::Table) -> Result<()> {
        let response = self
            .0
            .worker
            .call::<ecosystem_client::Reman, _, _>(CheckOptions {
                ecosystem: self.name().to_owned().into(),
                options: Self::create_options(options)?,
            })?;

        match response.problem {
            Some(problem) => bail!("{problem}"),
            None => Ok(()),
        }
    }

    pub fn find_workspaces(
        &self,
        build_folders: &[String],
        files: &[PathBuf],
    ) -> Result<Vec<PathBuf>> {
        let response = self
            .0
            .worker
            .collect_stream::<ecosystem_client::Reman, _, _>(FindWorkspaces {
                ecosystem: self.name().to_owned().into(),
                build_folders: build_folders.to_vec().into(),
                files: files
                    .iter()
                    .map(|file| file.to_slash())
                    .collect::<Vec<_>>()
                    .into(),
            })?;

        Ok(response
            .iter()
            .map(|workspace| workspace.path.to_native_path())
            .collect())
    }

    /// The packages of each workspace, in the order of `workspaces`.
    pub fn read_packages(
        &self,
        build_folders: &[String],
        workspaces: &[PathBuf],
    ) -> Result<Vec<Vec<Package>>> {
        let response = self
            .0
            .worker
            .collect_stream::<ecosystem_client::Reman, _, _>(ReadPackages {
                ecosystem: self.name().to_owned().into(),
                build_folders: build_folders.to_vec().into(),
                workspaces: workspaces
                    .iter()
                    .map(|workspace| workspace.to_slash())
                    .collect::<Vec<_>>()
                    .into(),
            })?;

        Ok(response
            .into_iter()
            .map(|packages| {
                packages
                    .workspace
                    .packages
                    .into_iter()
                    .map(reman::Package::into_package)
                    .collect()
            })
            .collect())
    }

    /// In the order of `packages`.
    pub fn read_version_states(&self, packages: &[&Package]) -> Result<Vec<VersionState>> {
        let response = self
            .0
            .worker
            .collect_stream::<ecosystem_client::Reman, _, _>(ReadVersionStates {
                ecosystem: self.name().to_owned().into(),
                packages: packages
                    .iter()
                    .map(|package| reman::Package::from_package(package))
                    .collect::<Vec<_>>()
                    .into(),
            })?;

        Ok(response
            .into_iter()
            .map(|package| package.state)
            .map(|state| VersionState {
                open: state.open,
                imports: state.imports,
            })
            .collect())
    }

    /// Each change reads the versions earlier changes write.
    pub fn write_versions(
        &self,
        changes: &[reman_es_core::VersionChange<'_>],
        edits: &mut FileEditSet,
    ) -> Result<()> {
        let response = self
            .0
            .worker
            .call::<ecosystem_client::Reman, _, _>(WriteVersions {
                ecosystem: self.name().to_owned().into(),
                build_folders: edits.build_folders().to_vec().into(),
                changes: changes
                    .iter()
                    .map(reman::VersionChange::from_change)
                    .collect::<Vec<_>>()
                    .into(),
                overlay: Self::create_overlay(edits).into(),
            })?;

        for write in response.writes {
            let (path, text) = write.into_write();

            edits.write(&path, text);
        }

        Ok(())
    }

    /// Runs from the repository root.
    pub fn lock_command(&self, options: &toml::Table, folders: &[PathBuf]) -> Result<Command> {
        let response = self
            .0
            .worker
            .call::<ecosystem_client::Reman, _, _>(CreateLockCommand {
                ecosystem: self.name().to_owned().into(),
                options: Self::create_options(options)?,
                folders: folders
                    .iter()
                    .map(|folder| folder.to_slash())
                    .collect::<Vec<_>>()
                    .into(),
            })?;

        Ok(response.command.into_command())
    }

    /// The version files `reman init` writes for packages without a version, in the order of `packages`.
    pub fn create_version_files(
        &self,
        packages: &[&Package],
    ) -> Result<Vec<Option<(PathBuf, String)>>> {
        let response = self
            .0
            .worker
            .call::<ecosystem_client::Reman, _, _>(CreateVersionFiles {
                ecosystem: self.name().to_owned().into(),
                packages: packages
                    .iter()
                    .map(|package| reman::Package::from_package(package))
                    .collect::<Vec<_>>()
                    .into(),
            })?;

        Ok(response
            .files
            .into_iter()
            .map(|file| file.map(FileWrite::into_write))
            .collect())
    }

    fn create_options(options: &toml::Table) -> Result<Options> {
        Ok(Options {
            text: toml::to_string(options)?,
        })
    }

    /// The writes a worker reads instead of the files.
    pub fn create_overlay(edits: &FileEditSet) -> Vec<FileWrite> {
        edits
            .writes()
            .into_iter()
            .map(FileWrite::from_write)
            .collect()
    }
}

impl LanguageRegistry {
    pub fn new(manager: &Arc<WorkerManager>) -> Result<Self> {
        let mut ecosystems = Vec::<Language>::new();
        let mut package_managers = Vec::<Arc<PackageManager>>::new();

        for worker in 0..manager.count() {
            let description = manager.describe(worker)?;
            let handle = WorkerHandle::new(Arc::clone(manager), worker);

            for ecosystem in &description.ecosystems {
                if let Some(other) = ecosystems
                    .iter()
                    .find(|other| other.name() == ecosystem.name)
                {
                    bail!(
                        "the workers {} and {} both serve the ecosystem `{}`",
                        other.0.worker.name(),
                        handle.name(),
                        ecosystem.name
                    );
                }

                ecosystems.push(Language::new(ecosystem, handle.clone())?);
            }

            for package_manager in &description.package_managers {
                package_managers.push(Arc::new(PackageManager::new(
                    package_manager,
                    handle.clone(),
                )?));
            }
        }

        for (index, manager) in package_managers.iter().enumerate() {
            if !ecosystems
                .iter()
                .any(|language| language.name() == manager.ecosystem())
            {
                bail!(
                    "the package manager {} needs the ecosystem {}, which no worker serves",
                    manager.name(),
                    manager.ecosystem()
                );
            }

            if package_managers[..index].iter().any(|other| {
                other.ecosystem() == manager.ecosystem() && other.name() == manager.name()
            }) {
                bail!(
                    "two workers serve the package manager {} of {}",
                    manager.name(),
                    manager.ecosystem()
                );
            }
        }

        let mut build_folders = package_managers
            .iter()
            .flat_map(|manager| manager.build_folders().iter().cloned())
            .collect::<Vec<_>>();

        build_folders.sort_unstable();
        build_folders.dedup();

        Ok(LanguageRegistry {
            ecosystems,
            package_managers,
            build_folders,
        })
    }

    pub fn all(&self) -> &[Language] {
        &self.ecosystems
    }

    pub fn package_managers(&self) -> &[Arc<PackageManager>] {
        &self.package_managers
    }

    /// Matches an ecosystem name or prefix, such as `rust` or `rs`.
    pub fn find(&self, text: &str) -> Result<Language> {
        self.ecosystems
            .iter()
            .find(|language| language.name() == text || language.prefix() == text)
            .cloned()
            .with_context(|| {
                let names = self
                    .ecosystems
                    .iter()
                    .map(Language::name)
                    .collect::<Vec<_>>();

                format!(
                    "unknown language `{text}`: {} (a worker of [catalogs] in reman.toml serves each)",
                    names.join(", ")
                )
            })
    }

    pub fn build_folders(&self) -> &[String] {
        &self.build_folders
    }

    pub fn package_managers_of<'a>(
        &'a self,
        language: &'a Language,
    ) -> impl Iterator<Item = &'a Arc<PackageManager>> + 'a {
        self.package_managers
            .iter()
            .filter(|manager| manager.ecosystem() == language.name())
    }

    /// For each workspace of the language: the configured package manager, the only one, or the one the workspace's
    /// files name; `None` for an ecosystem that finds its own packages.
    pub fn select_package_managers(
        &self,
        language: &Language,
        setting: Option<&str>,
        workspaces: &[PathBuf],
    ) -> Result<Vec<Option<Arc<PackageManager>>>> {
        let managers = self.package_managers_of(language).collect::<Vec<_>>();
        let names = || {
            managers
                .iter()
                .map(|manager| manager.name())
                .collect::<Vec<_>>()
                .join(", ")
        };

        if language.has_discovery() {
            if let Some(name) = setting {
                bail!(
                    "{language} finds its own packages: `package-manager = \"{name}\"` names none"
                );
            }

            return Ok(vec![None; workspaces.len()]);
        }

        if let Some(name) = setting {
            let manager = managers
                .iter()
                .find(|manager| manager.name() == name)
                .with_context(|| {
                    format!(
                        "unknown package manager `{name}` of {language}: {}",
                        names()
                    )
                })?;

            return Ok(vec![Some(Arc::clone(manager)); workspaces.len()]);
        }

        let detections = match managers.as_slice() {
            [] => bail!("{language} has no package manager that a worker serves"),
            [_] => vec![vec![true; workspaces.len()]],
            _ => managers
                .iter()
                .map(|manager| manager.detect(workspaces))
                .collect::<Result<Vec<_>>>()?,
        };

        workspaces
            .iter()
            .enumerate()
            .map(|(index, workspace)| {
                let matches = managers
                    .iter()
                    .zip(&detections)
                    .filter(|(_, detections)| detections[index])
                    .map(|(manager, _)| *manager)
                    .collect::<Vec<_>>();

                match matches.as_slice() {
                    [manager] => Ok(Some(Arc::clone(manager))),
                    [] => bail!(
                        "no package manager of {language} detected in {}: set `package-manager` in [languages.{language}] ({})",
                        workspace.to_slash(),
                        names()
                    ),
                    _ => bail!(
                        "{} is a workspace of both {}: set `package-manager` in [languages.{language}]",
                        workspace.to_slash(),
                        matches
                            .iter()
                            .map(|manager| manager.name())
                            .collect::<Vec<_>>()
                            .join(" and ")
                    ),
                }
            })
            .collect()
    }
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.name() == other.name()
    }
}

impl Eq for Language {}

impl PartialOrd for Language {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Language {
    fn cmp(&self, other: &Self) -> Ordering {
        self.name().cmp(other.name())
    }
}

impl Hash for Language {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.name().hash(state);
    }
}

impl fmt::Debug for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
