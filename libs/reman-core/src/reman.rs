use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail};
use reman_es_core::FileTree;
use reman_worker_manager::{WorkerKind, WorkerManager};

use crate::checkout::Checkout;
use crate::host::Host;
use crate::language::LanguageRegistry;
use crate::registry::Registry;
use crate::repository::Repository;
use crate::worker::WorkerHandle;

/// Worker descriptions are read without starting workers.
#[derive(Clone)]
pub struct Reman {
    workers: Arc<WorkerManager>,
    languages: Arc<LanguageRegistry>,
    version_controls: Arc<Vec<(String, WorkerHandle)>>,
    registries: Arc<Vec<Arc<Registry>>>,
    hosts: Arc<Vec<Arc<Host>>>,
}

impl Reman {
    pub fn new(workers: WorkerManager) -> Result<Self> {
        let workers = Arc::new(workers);
        let mut version_controls = Vec::new();
        let mut registries = Vec::new();
        let mut hosts = Vec::new();

        for worker in 0..workers.count() {
            let description = workers.describe(worker)?;
            let handle = WorkerHandle::new(Arc::clone(&workers), worker);

            for name in &description.version_controls {
                version_controls.push((name.clone(), handle.clone()));
            }

            for registry in &description.registries {
                registries.push(Arc::new(Registry::new(registry, handle.clone())));
            }

            for host in &description.hosts {
                hosts.push(Arc::new(Host::new(host, handle.clone())));
            }
        }

        Ok(Reman {
            languages: Arc::new(LanguageRegistry::new(&workers)?),
            workers,
            version_controls: Arc::new(version_controls),
            registries: Arc::new(registries),
            hosts: Arc::new(hosts),
        })
    }

    pub fn root(&self) -> &Path {
        self.workers.root()
    }

    pub fn workers(&self) -> &WorkerManager {
        &self.workers
    }

    pub fn languages(&self) -> &LanguageRegistry {
        &self.languages
    }

    pub fn hosts(&self) -> &[Arc<Host>] {
        &self.hosts
    }

    pub fn find_host(&self, name: &str) -> Option<&Arc<Host>> {
        self.hosts.iter().find(|host| host.name() == name)
    }

    pub fn find_registry(&self, name: &str) -> Option<&Arc<Registry>> {
        self.registries
            .iter()
            .find(|registry| registry.name() == name)
    }

    pub fn tree<'a>(&'a self, root: &'a Path) -> FileTree<'a> {
        FileTree::new(root, self.languages.build_folders())
    }

    /// The named version control, or without a name the only one a worker serves.
    pub fn open(&self, name: Option<&str>) -> Result<Checkout> {
        let matches = self
            .version_controls
            .iter()
            .filter(|(other, _)| name.is_none_or(|name| other == name))
            .collect::<Vec<_>>();

        match (matches.as_slice(), name) {
            ([(name, worker)], _) => Ok(Checkout::new(name, worker.clone())),
            ([], Some(name)) => bail!(
                "no worker serves the {} `{name}`",
                WorkerKind::VersionControl
            ),
            ([], None) => bail!("no worker serves a {}", WorkerKind::VersionControl),
            (_, _) => bail!(
                "several workers serve a {}: name one in [repository] `vcs`",
                WorkerKind::VersionControl
            ),
        }
    }

    /// Uses the same workers at another repository root.
    pub fn with_root(&self, root: &Path) -> Result<Reman> {
        Reman::new(self.workers.with_root(root))
    }

    pub fn load(&self) -> Result<Repository> {
        Repository::load_with(self, self.root(), &[])
    }

    pub fn load_with(&self, overlay: &[(PathBuf, String)]) -> Result<Repository> {
        Repository::load_with(self, self.root(), overlay)
    }
}
