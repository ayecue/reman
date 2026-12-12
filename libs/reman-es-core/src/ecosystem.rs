use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::{DefaultTaskTable, FileEditor, FileTree, Package, VersionChange};

pub const FIRST_VERSION: &str = "0.1.0";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VersionSource {
    Manifest,
    History,
}

pub trait Ecosystem: Send + Sync {
    fn name(&self) -> &str;

    fn prefix(&self) -> &str;

    fn version_scheme(&self) -> &dyn VersionScheme;

    /// Returns `None` for ecosystems without package managers.
    fn discovery(&self) -> Option<&dyn PackageDiscovery> {
        None
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        Ok(DefaultTaskTable::default())
    }

    /// Validates ecosystem-specific keys in `[languages.<name>]`.
    fn check_options(&self, options: &toml::Table) -> Result<()> {
        if let Some(key) = options.keys().next() {
            bail!("unknown key `{key}`");
        }

        Ok(())
    }
}

pub trait PackageDiscovery: Send + Sync {
    fn find_workspaces(&self, tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>>;

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>>;
}

pub trait VersionScheme: Send + Sync {
    fn source(&self) -> VersionSource {
        VersionSource::Manifest
    }

    /// Each change observes versions written by earlier changes.
    fn write_versions(
        &self,
        changes: &[VersionChange<'_>],
        edits: &mut dyn FileEditor,
    ) -> Result<()>;

    /// Releases must lock open versions.
    fn has_open_version(&self, _root: &Path, _package: &Package) -> Result<bool> {
        Ok(false)
    }

    fn read_imports(&self, _root: &Path, _package: &Package) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    /// `folders` is a shell-quoted list.
    fn lock_command(&self, _options: &toml::Table, _folders: &str) -> Result<String> {
        bail!("its versions can't be locked")
    }

    /// Used by `reman init` when the package has no version.
    fn version_file(&self, _root: &Path, _package: &Package) -> Result<Option<(PathBuf, String)>> {
        Ok(None)
    }
}
