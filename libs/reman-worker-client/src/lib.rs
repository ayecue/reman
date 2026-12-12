mod cache;
mod description;
mod ecosystem;
mod lock;
mod manifest;
mod package_manager;
mod process;
mod store;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
pub use cache::PluginCache;
pub use ecosystem::RemoteEcosystem;
pub use lock::{PluginLock, PluginLockEntry};
pub use manifest::{PluginBinary, PluginManifest};
pub use package_manager::RemotePackageManager;
use process::WorkerProcess;
use reman_core::config::{PluginProgram, PluginTable};
use reman_core::plugin::{Plugin, PluginLoader};
pub use store::{PluginState, PluginStatus, PluginStore};

/// Starts one process per plugin and run when the plugin loads.
#[derive(Clone, Default)]
pub struct WorkerLoader {
    usage: Arc<WorkerUsage>,
    store: Option<PluginStore>,
}

#[derive(Default)]
pub struct WorkerUsage {
    spawns: AtomicUsize,
    calls: Mutex<BTreeMap<String, usize>>,
}

impl WorkerLoader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_store(store: PluginStore) -> Self {
        WorkerLoader {
            store: Some(store),
            ..Self::default()
        }
    }

    pub fn usage(&self) -> &WorkerUsage {
        &self.usage
    }

    fn find_program(
        &self,
        root: &Path,
        name: &str,
        table: &PluginTable,
    ) -> Result<(PathBuf, Option<String>)> {
        match table.program()? {
            PluginProgram::Local { path, build } => Ok((root.join(path), build.map(str::to_owned))),
            PluginProgram::Release { source } => {
                let store = match &self.store {
                    Some(store) => store.clone(),
                    None => PluginStore::new(PluginCache::find()?),
                };

                Ok((store.locate(root, name, source)?, None))
            }
        }
    }
}

impl WorkerUsage {
    pub fn spawns(&self) -> usize {
        self.spawns.load(Ordering::SeqCst)
    }

    pub fn calls(&self) -> BTreeMap<String, usize> {
        self.calls
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn count_spawn(&self) {
        self.spawns.fetch_add(1, Ordering::SeqCst);
    }

    fn count_call(&self, operation: &str) {
        *self
            .calls
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .entry(operation.to_owned())
            .or_default() += 1;
    }
}

impl PluginLoader for WorkerLoader {
    fn load(&self, root: &Path, name: &str, table: &PluginTable) -> Result<Plugin> {
        if table.ecosystems.is_empty() && table.package_managers.is_empty() {
            bail!("`ecosystems` and `package-managers` name nothing the worker serves");
        }

        let (path, build) = self.find_program(root, name, table)?;
        let process = Arc::new(WorkerProcess::new(
            name,
            path,
            build,
            root,
            Arc::clone(&self.usage),
        ));
        let description = process.description()?;
        let mut plugin = Plugin::default();

        for ecosystem in &table.ecosystems {
            let entry = description.find_ecosystem(ecosystem).with_context(|| {
                format!("the worker `{name}` serves no ecosystem `{ecosystem}`")
            })?;

            plugin.ecosystems.push(Arc::new(RemoteEcosystem::new(
                Arc::clone(&process),
                entry.clone(),
            )));
        }

        for manager in &table.package_managers {
            let entry = description.find_package_manager(manager).with_context(|| {
                format!("the worker `{name}` serves no package manager `{manager}`")
            })?;

            plugin
                .package_managers
                .push(Arc::new(RemotePackageManager::new(
                    Arc::clone(&process),
                    entry.clone(),
                )));
        }

        Ok(plugin)
    }
}
