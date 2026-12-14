mod lock;
mod workspace;

use std::path::{Path, PathBuf};

use anyhow::Result;
use lock::PnpmLock;
use reman_es_core::{DefaultTaskTable, FileTree, Package, PackageDiscovery};
use reman_es_typescript::PackageJson;
use reman_pm_core::{LockChange, LockFileHandler, PackageManager, PublishPlan, PublishRequest};
use reman_pm_npm::{NpmPublication, NpmRegistry};
use workspace::PnpmWorkspace;

pub struct Pnpm;

impl PackageManager for Pnpm {
    fn name(&self) -> &str {
        "pnpm"
    }

    fn ecosystem(&self) -> &str {
        "typescript"
    }

    fn build_folders(&self) -> Vec<String> {
        vec!["node_modules".to_owned()]
    }

    fn detect(&self, root: &Path, workspace: &Path) -> Result<bool> {
        let folder = root.join(workspace);

        if folder.join(PnpmWorkspace::FILE_NAME).is_file()
            || folder.join(PnpmLock::FILE_NAME).is_file()
        {
            return Ok(true);
        }

        PackageJson::names_package_manager(root, workspace, "pnpm")
    }

    fn lock_file_handler(&self) -> Option<&dyn LockFileHandler> {
        Some(self)
    }

    fn registry(&self) -> Option<&str> {
        Some(NpmRegistry::NAME)
    }

    fn publish_plan(&self, request: &PublishRequest<'_>) -> Result<PublishPlan> {
        NpmPublication {
            pack_program: "pnpm",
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

impl PackageDiscovery for Pnpm {
    fn find_workspaces(&self, _tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        Ok(files
            .iter()
            .filter(|file| {
                file.file_name()
                    .is_some_and(|name| name == PnpmWorkspace::FILE_NAME)
            })
            .map(|file| file.parent().unwrap_or(Path::new("")).to_path_buf())
            .collect())
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        PnpmWorkspace::read(tree.root(), workspace)?.find_packages(tree)
    }
}

impl LockFileHandler for Pnpm {
    fn lock_files(&self, workspace: &Path) -> Result<Vec<PathBuf>> {
        Ok(vec![workspace.join(PnpmLock::FILE_NAME)])
    }

    fn lock_changes(&self, lock: &Path, before: &str, after: &str) -> Result<Vec<LockChange>> {
        Ok(PnpmLock::parse(before)?.find_changes(&PnpmLock::parse(after)?, lock))
    }
}
