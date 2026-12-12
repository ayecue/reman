use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use indexmap::IndexMap;
use reman_es_core::{Ecosystem, FileTree};
use reman_host_core::Host;
use reman_pm_core::PackageManager;
use reman_vcs_core::{Checkout, VersionControl};

use crate::config::{self, PluginTable};
use crate::language::LanguageRegistry;
use crate::plugin::{Plugin, PluginLoader};
use crate::repository::Repository;

#[derive(Clone)]
pub struct Reman {
    languages: Arc<LanguageRegistry>,
    version_control: Option<Arc<dyn VersionControl>>,
    hosts: Arc<Vec<Arc<dyn Host>>>,
    plugin_loader: Option<Arc<dyn PluginLoader>>,
    plugin_cache: Arc<Mutex<BTreeMap<(PathBuf, String), Plugin>>>,
}

#[derive(Default)]
pub struct RemanBuilder {
    ecosystems: Vec<Arc<dyn Ecosystem>>,
    package_managers: Vec<Arc<dyn PackageManager>>,
    version_control: Option<Arc<dyn VersionControl>>,
    hosts: Vec<Arc<dyn Host>>,
    plugin_loader: Option<Arc<dyn PluginLoader>>,
}

impl Reman {
    pub fn builder() -> RemanBuilder {
        RemanBuilder::default()
    }

    pub fn languages(&self) -> &LanguageRegistry {
        &self.languages
    }

    pub fn hosts(&self) -> &[Arc<dyn Host>] {
        &self.hosts
    }

    pub fn find_host(&self, name: &str) -> Option<&Arc<dyn Host>> {
        self.hosts.iter().find(|host| host.name() == name)
    }

    /// Skips plugins whose ecosystems and package managers are already registered.
    pub fn with_plugins(
        &self,
        root: &Path,
        plugins: &IndexMap<String, PluginTable>,
    ) -> Result<Reman> {
        let plugins = plugins
            .iter()
            .filter(|(_, table)| {
                !table.ecosystems.iter().all(|name| {
                    self.languages
                        .all()
                        .iter()
                        .any(|language| language.name() == name)
                }) || !table.package_managers.iter().all(|name| {
                    self.languages
                        .package_managers()
                        .iter()
                        .any(|manager| manager.name() == name)
                })
            })
            .collect::<Vec<_>>();

        if plugins.is_empty() {
            return Ok(self.clone());
        }

        let Some(loader) = &self.plugin_loader else {
            bail!(
                "{}: this reman runs no plugins ([plugins.{}])",
                config::FILE_NAME,
                plugins[0].0
            );
        };
        let mut extension = Plugin::default();

        for (name, table) in plugins {
            let key = (root.to_owned(), name.clone());
            let mut cache = self
                .plugin_cache
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let plugin = match cache.get(&key) {
                Some(plugin) => plugin.clone(),
                None => {
                    let plugin = loader
                        .load(root, name, table)
                        .with_context(|| format!("{}: [plugins.{name}]", config::FILE_NAME))?;

                    cache.insert(key, plugin.clone());

                    plugin
                }
            };

            extension.ecosystems.extend(plugin.ecosystems);
            extension.package_managers.extend(plugin.package_managers);
        }

        Ok(Reman {
            languages: Arc::new(
                self.languages
                    .extend(extension)
                    .with_context(|| format!("{}: [plugins]", config::FILE_NAME))?,
            ),
            ..self.clone()
        })
    }

    pub fn tree<'a>(&'a self, root: &'a Path) -> FileTree<'a> {
        FileTree::new(root, self.languages.build_folders())
    }

    pub fn open(&self, folder: &Path) -> Result<Box<dyn Checkout>> {
        self.version_control
            .as_ref()
            .context("no version control is linked")?
            .open(folder)
    }

    pub fn find(&self, start: &Path) -> Result<Repository> {
        Repository::find(self, start)
    }

    pub fn load(&self, root: &Path) -> Result<Repository> {
        Repository::load_with(self, root, &[])
    }

    pub fn load_with(&self, root: &Path, overlay: &[(PathBuf, String)]) -> Result<Repository> {
        Repository::load_with(self, root, overlay)
    }
}

impl RemanBuilder {
    pub fn ecosystem(mut self, ecosystem: impl Ecosystem + 'static) -> Self {
        self.ecosystems.push(Arc::new(ecosystem));

        self
    }

    pub fn package_manager(mut self, manager: impl PackageManager + 'static) -> Self {
        self.package_managers.push(Arc::new(manager));

        self
    }

    pub fn version_control(mut self, version_control: impl VersionControl + 'static) -> Self {
        self.version_control = Some(Arc::new(version_control));

        self
    }

    pub fn plugin_loader(mut self, loader: impl PluginLoader + 'static) -> Self {
        self.plugin_loader = Some(Arc::new(loader));

        self
    }

    pub fn host(mut self, host: impl Host + 'static) -> Self {
        self.hosts.push(Arc::new(host));

        self
    }

    pub fn build(self) -> Result<Reman> {
        Ok(Reman {
            languages: Arc::new(LanguageRegistry::new(
                self.ecosystems,
                self.package_managers,
            )?),
            version_control: self.version_control,
            hosts: Arc::new(self.hosts),
            plugin_loader: self.plugin_loader,
            plugin_cache: Arc::default(),
        })
    }
}
