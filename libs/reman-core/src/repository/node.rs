use std::path::{Path, PathBuf};
use std::sync::Arc;

use indexmap::IndexMap;
use reman_es_core::{DefaultTaskTable, Package};

use crate::config::{ProjectDefaults, ProjectSettings, TaskTable};
use crate::language::Language;
use crate::package_manager::PackageManager;

pub struct Workspace {
    pub path: PathBuf,
    pub language: Language,
    pub package_manager: Option<Arc<PackageManager>>,
    pub task_defaults: DefaultTaskTable,
    pub prefix: String,
    pub development: bool,
    pub defaults: ProjectDefaults,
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

    /// The package manager, when it has lock files.
    pub fn lock_manager(&self) -> Option<&Arc<PackageManager>> {
        self.package_manager
            .as_ref()
            .filter(|manager| manager.has_lock_files())
    }
}

pub struct Node {
    pub id: String,
    pub name: String,
    pub language: Language,
    pub workspace: usize,
    pub package: Package,
    /// The group whose packages release at one version: one `[version-groups]` declares, or the ecosystem's, such
    /// as a Cargo workspace's inherited version.
    pub version_group: Option<String>,
    pub project: Option<ProjectSettings>,
    pub defaults: ProjectDefaults,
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
