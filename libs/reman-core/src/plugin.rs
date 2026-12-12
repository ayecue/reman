use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use reman_es_core::Ecosystem;
use reman_pm_core::PackageManager;

use crate::config::PluginTable;

pub trait PluginLoader: Send + Sync {
    fn load(&self, root: &Path, name: &str, table: &PluginTable) -> Result<Plugin>;
}

#[derive(Clone, Default)]
pub struct Plugin {
    pub ecosystems: Vec<Arc<dyn Ecosystem>>,
    pub package_managers: Vec<Arc<dyn PackageManager>>,
}
