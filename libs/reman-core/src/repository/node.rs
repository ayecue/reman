use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail};
use indexmap::IndexMap;
use reman_es_core::{DefaultTaskTable, Package, PackageDiscovery, PathExt};
use reman_pm_core::{LockFileHandler, PackageManager};

use crate::config::{ProjectBase, ProjectSettings, TaskTable};
use crate::language::Language;

pub struct Workspace {
    pub path: PathBuf,
    pub language: Language,
    pub package_manager: Option<Arc<dyn PackageManager>>,
    pub task_defaults: DefaultTaskTable,
    pub prefix: String,
    pub development: bool,
    pub defaults: ProjectBase,
    pub tasks: IndexMap<String, TaskTable>,
    pub origin: PathBuf,
}

impl Workspace {
    pub fn find_closest(workspaces: &[Workspace], folder: &Path) -> Option<usize> {
        workspaces
            .iter()
            .enumerate()
            .filter(|(_, workspace)| folder.starts_with(&workspace.path))
            .max_by_key(|(_, workspace)| workspace.path.components().count())
            .map(|(index, _)| index)
    }

    pub fn discovery(&self) -> Result<&dyn PackageDiscovery> {
        match (&self.package_manager, self.language.discovery()) {
            (Some(manager), _) => Ok(&**manager),
            (None, Some(discovery)) => Ok(discovery),
            (None, None) => bail!(
                "{}: {} needs a package manager",
                self.path.to_slash(),
                self.language
            ),
        }
    }

    pub fn lock_file_handler(&self) -> Option<&dyn LockFileHandler> {
        self.package_manager.as_ref()?.lock_file_handler()
    }
}

pub struct Node {
    pub id: String,
    pub name: String,
    pub language: Language,
    pub workspace: usize,
    pub package: Package,
    pub project: Option<ProjectSettings>,
    pub defaults: ProjectBase,
    pub tasks: IndexMap<String, TaskTable>,
}

impl Node {
    pub fn path(&self) -> &Path {
        &self.package.path
    }

    pub fn is_project(&self) -> bool {
        self.project.is_some()
    }

    pub fn is_release_target(&self) -> bool {
        self.project.as_ref().is_some_and(|project| project.release)
    }

    pub fn changelog(&self) -> PathBuf {
        let changelog = self
            .project
            .as_ref()
            .map_or(&self.defaults.changelog, |project| &project.changelog);

        self.package.path.join(&changelog.value)
    }

    pub fn skip(&self) -> &[String] {
        &self
            .project
            .as_ref()
            .map_or(&self.defaults.skip, |project| &project.skip)
            .value
    }
}
