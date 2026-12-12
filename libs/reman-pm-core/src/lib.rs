mod http;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
pub use http::HttpClient;
use reman_es_core::{DefaultTaskTable, FileEditor, Package, PackageDiscovery, VersionChange};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryPackage {
    pub name: String,
    pub version: semver::Version,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LockChange {
    Folder(PathBuf),
    Package(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishCommand {
    pub arguments: Vec<String>,
    /// Set over the inherited environment.
    pub variables: Vec<(String, String)>,
}

impl PublishCommand {
    /// `NAME=value program arguments…`, the way a shell runs it.
    pub fn format(&self) -> String {
        self.variables
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .chain(self.arguments.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub trait PackageManager: PackageDiscovery {
    fn name(&self) -> &str;

    fn ecosystem(&self) -> &str;

    /// Build-output folders excluded from package discovery.
    fn build_folders(&self) -> Vec<String> {
        Vec::new()
    }

    /// Detects a lock file or a package-manager declaration in the workspace manifest.
    fn detect(&self, root: &Path, workspace: &Path) -> Result<bool>;

    fn lock_file_handler(&self) -> Option<&dyn LockFileHandler> {
        None
    }

    fn registry(&self) -> Option<&dyn Registry> {
        None
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        Ok(DefaultTaskTable::default())
    }
}

pub trait Registry: Send + Sync {
    fn name(&self) -> &str;

    /// Any variable can supply the upload token.
    fn token_variables(&self) -> &[&str];

    fn has_version(&self, http: &HttpClient, package: &Package, version: &str) -> Result<bool>;

    /// Runs in the workspace folder and uploads the packages, in the order of their dependencies.
    fn publish_command(&self, packages: &[&Package]) -> PublishCommand;

    /// Runs before the publish commands of a real upload from the workspace folder.
    fn prepare_publish(&self, _workspace: &Path, _packages: &[&Package]) -> Result<()> {
        Ok(())
    }

    /// The time from which the registry accepts uploads again, when the publish command's stderr reports a rate limit.
    fn retry_time(&self, _stderr: &str) -> Option<SystemTime> {
        None
    }
}

pub trait LockFileHandler: Send + Sync {
    fn lock_files(&self, workspace: &Path) -> Result<Vec<PathBuf>>;

    fn lock_changes(&self, lock: &Path, before: &str, after: &str) -> Result<Vec<LockChange>>;

    fn parse_registry_packages(&self, _text: &str) -> Result<Vec<RegistryPackage>> {
        Ok(Vec::new())
    }

    fn update_command(
        &self,
        _lock: &str,
        _packages: &[(&str, String)],
        _depth: usize,
    ) -> Result<Option<Vec<String>>> {
        Ok(None)
    }

    /// Ignores lock files without the package version.
    fn write_versions(
        &self,
        _changes: &[VersionChange<'_>],
        _edits: &mut dyn FileEditor,
    ) -> Result<()> {
        Ok(())
    }
}
