mod lock;
mod publication;
mod registry;
mod workspace;

use std::path::{Path, PathBuf};

use anyhow::Result;
use lock::PackageLock;
pub use publication::NpmPublication;
pub use registry::NpmRegistry;
use reman_es_core::{DefaultTaskTable, FileTree, Package, PackageDiscovery};
use reman_es_typescript::PackageJson;
use reman_pm_core::{
    LockChange, LockFileHandler, PackageManager, PublishPlan, PublishRequest, RegistryPackage,
};
use workspace::NpmWorkspace;

pub struct Npm;

impl PackageManager for Npm {
    fn name(&self) -> &str {
        "npm"
    }

    fn ecosystem(&self) -> &str {
        "typescript"
    }

    fn build_folders(&self) -> Vec<String> {
        vec!["node_modules".to_owned()]
    }

    fn detect(&self, root: &Path, workspace: &Path) -> Result<bool> {
        if root.join(workspace).join(PackageLock::FILE_NAME).is_file() {
            return Ok(true);
        }

        PackageJson::names_package_manager(root, workspace, "npm")
    }

    fn lock_file_handler(&self) -> Option<&dyn LockFileHandler> {
        Some(self)
    }

    fn registry(&self) -> Option<&str> {
        Some(NpmRegistry::NAME)
    }

    fn publish_plan(&self, request: &PublishRequest<'_>) -> Result<PublishPlan> {
        NpmPublication {
            pack_program: "npm",
            has_identity: std::env::var_os(NpmRegistry::IDENTITY_VARIABLE).is_some(),
        }
        .create_plan(request)
    }

    fn package_file_name(&self, package: &Package) -> Option<String> {
        NpmPublication::name_file(package)
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        DefaultTaskTable::parse(include_str!("tasks.toml"))
    }
}

impl PackageDiscovery for Npm {
    fn find_workspaces(&self, tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let mut workspaces = Vec::new();

        for file in files.iter().filter(|file| {
            file.file_name()
                .is_some_and(|name| name == PackageJson::FILE_NAME)
        }) {
            let folder = file.parent().unwrap_or(Path::new("")).to_path_buf();

            if PackageJson::read(tree.root(), &folder)?
                .field("workspaces")
                .is_some()
            {
                workspaces.push(folder);
            }
        }

        Ok(workspaces)
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        NpmWorkspace::read(tree.root(), workspace)?.find_packages(tree)
    }
}

impl LockFileHandler for Npm {
    fn lock_files(&self, workspace: &Path) -> Result<Vec<PathBuf>> {
        Ok(vec![workspace.join(PackageLock::FILE_NAME)])
    }

    /// package-lock.json resolves the dependencies of all packages in one `node_modules` tree, so a change
    /// isn't attributed to a package.
    fn lock_changes(&self, _lock: &Path, _before: &str, _after: &str) -> Result<Vec<LockChange>> {
        Ok(Vec::new())
    }

    fn parse_registry_packages(&self, text: &str) -> Result<Vec<RegistryPackage>> {
        PackageLock::parse(text)?.registry_packages()
    }
}
