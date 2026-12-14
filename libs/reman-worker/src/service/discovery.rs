use std::path::Path;

use anyhow::{Context, Result};
use reman_es_core::{FileTree, PackageDiscovery, PathExt, SlashPath};
use reman_schema::reman::{Package, Workspace};

pub struct DiscoveryCall<'a> {
    pub discovery: &'a dyn PackageDiscovery,
    pub root: &'a Path,
    pub build_folders: &'a [String],
}

impl DiscoveryCall<'_> {
    pub fn find_workspaces(&self, files: &[String]) -> Result<Vec<String>> {
        let files = files
            .iter()
            .map(|file| file.to_native_path())
            .collect::<Vec<_>>();

        Ok(self
            .discovery
            .find_workspaces(&FileTree::new(self.root, self.build_folders), &files)?
            .iter()
            .map(|folder| folder.to_slash())
            .collect())
    }

    pub fn read_workspace(&self, workspace: &str) -> Result<Workspace> {
        let packages = self
            .discovery
            .packages(
                &FileTree::new(self.root, self.build_folders),
                &workspace.to_native_path(),
            )
            .with_context(|| {
                format!(
                    "reading the workspace {}",
                    workspace.to_native_path().describe_folder()
                )
            })?;

        Ok(Workspace {
            path: workspace.to_owned(),
            packages: packages.iter().map(Package::from_package).collect(),
        })
    }
}
