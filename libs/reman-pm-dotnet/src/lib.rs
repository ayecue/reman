use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use reman_es_core::{DefaultTaskTable, FileTree, Package, PackageDiscovery};
use reman_es_dotnet::{MsBuildFile, PackageFolder};
use reman_pm_core::PackageManager;

/// A workspace has `Directory.Build.props`; each direct child containing projects is a package.
pub struct DotnetCli;

impl PackageManager for DotnetCli {
    fn name(&self) -> &str {
        "dotnet"
    }

    fn ecosystem(&self) -> &str {
        "dotnet"
    }

    fn build_folders(&self) -> Vec<String> {
        vec!["bin".to_owned(), "obj".to_owned()]
    }

    fn detect(&self, _root: &Path, _workspace: &Path) -> Result<bool> {
        Ok(true)
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        DefaultTaskTable::parse(include_str!("tasks.toml"))
    }
}

impl PackageDiscovery for DotnetCli {
    fn find_workspaces(&self, _tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let projects = files
            .iter()
            .filter(|file| MsBuildFile::is_project(file))
            .collect::<Vec<_>>();
        let mut workspaces: Vec<PathBuf> = Vec::new();

        for props in files.iter().filter(|file| {
            file.file_name()
                .is_some_and(|name| name == MsBuildFile::DIRECTORY_PROPS)
        }) {
            let folder = props.parent().unwrap_or(Path::new("")).to_path_buf();
            let has_packages = projects.iter().any(|project| {
                project.starts_with(&folder)
                    && project.components().count() > folder.components().count() + 1
            });

            if has_packages && !workspaces.iter().any(|other| folder.starts_with(other)) {
                workspaces.push(folder);
            }
        }

        Ok(workspaces)
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        let mut folders = BTreeMap::<PathBuf, Vec<PathBuf>>::new();

        for project in tree.files(workspace, MsBuildFile::is_project) {
            let Ok(inside) = project.strip_prefix(workspace) else {
                continue;
            };

            if let (Some(first), true) =
                (inside.components().next(), inside.components().count() > 1)
            {
                folders
                    .entry(workspace.join(first))
                    .or_default()
                    .push(project);
            }
        }

        folders
            .into_iter()
            .map(|(path, projects)| PackageFolder::new(path, projects).into_package(tree))
            .collect()
    }
}
