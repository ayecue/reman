use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Result, bail};
use reman_es_core::{
    Command, DefaultTaskTable, FileEditor, Package, PackageDiscovery, VersionChange,
};
use reman_http::{AuthorizedClient, HttpClient};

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

/// `packages` is in dependency order.
pub struct PublishRequest<'a> {
    pub root: &'a Path,
    pub registry: &'a str,
    /// Relative to `root`.
    pub workspace: &'a Path,
    pub packages: Vec<PublishPackage<'a>>,
    /// Absolute.
    pub output: &'a Path,
    /// `None` indicates `reman-package-manager` 1.0, which has no authentication field; the package manager decides
    /// from its own environment.
    pub authentication: Option<PublishAuthentication>,
}

/// A CI identity attests the packages uploaded by the commands.
#[derive(Clone, Copy)]
pub struct PublishAuthentication {
    pub uses_token: bool,
    pub uses_identity: bool,
}

pub struct PublishPackage<'a> {
    pub package: &'a Package,
    /// An absolute path of a package file to upload instead of packing the package from its sources.
    pub file: Option<PathBuf>,
}

/// Paths in `removals` and `files` are absolute. Removals happen before the first upload of a real run; file
/// writes happen before its commands.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PublishPlan {
    pub removals: Vec<PathBuf>,
    pub files: Vec<(PathBuf, String)>,
    pub steps: Vec<PublishStep>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishStep {
    pub packages: Vec<String>,
    pub commands: Vec<Command>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UploadFailure {
    RateLimit(SystemTime),
    Duplicate,
    Other,
}

pub trait PackageManager: PackageDiscovery {
    fn name(&self) -> &str;

    fn ecosystem(&self) -> &str;

    fn build_folders(&self) -> Vec<String> {
        Vec::new()
    }

    /// Detects a lock file or a package-manager declaration in the workspace manifest.
    fn detect(&self, root: &Path, workspace: &Path) -> Result<bool>;

    fn lock_file_handler(&self) -> Option<&dyn LockFileHandler> {
        None
    }

    /// The registry it publishes to by default.
    fn registry(&self) -> Option<&str> {
        None
    }

    fn publish_plan(&self, request: &PublishRequest<'_>) -> Result<PublishPlan> {
        bail!(
            "{} publishes to no registry `{}`",
            self.name(),
            request.registry
        )
    }

    /// `None` means the package manager cannot upload a package file.
    fn package_file_name(&self, _package: &Package) -> Option<String> {
        None
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        Ok(DefaultTaskTable::default())
    }
}

pub trait Registry: Send + Sync {
    fn name(&self) -> &str;

    fn token_variables(&self) -> &[&str];

    fn token_origins(&self) -> Vec<String>;

    /// The `Authorization` value with `{token}` for the token.
    fn authorization(&self) -> &str;

    /// Variables whose presence lets the upload commands authenticate through the CI's identity instead of a token.
    fn identity_variables(&self) -> &[&str] {
        &[]
    }

    /// `http` reads anonymously; `client` sends through reman, with the token when reman has one.
    fn has_version(
        &self,
        http: &HttpClient,
        client: &dyn AuthorizedClient,
        name: &str,
        version: &str,
    ) -> Result<bool>;

    fn classify_failure(&self, _output: &str) -> UploadFailure {
        UploadFailure::Other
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
