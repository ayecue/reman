use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use indexmap::IndexMap;
use reman_es_core::VersionSource;
use tempfile::TempDir;

use crate::changes::ReleaseRecord;
use crate::checkout::Checkout;
use crate::language::Language;
use crate::package_manager::PackageManager;
use crate::repository::{Repository, WorkspaceReader};

/// The files of a commit, in a temporary folder.
pub(super) struct CommitTree {
    root: TempDir,
}

impl CommitTree {
    pub fn write(repository: &Repository, git: &Checkout, commit: &str) -> Result<Self> {
        let mut paths = repository
            .tree()
            .files(Path::new(""), |_| true)
            .into_iter()
            .collect::<BTreeSet<_>>();

        paths.extend(git.diff_paths(commit)?);

        let paths = paths.into_iter().collect::<Vec<_>>();
        let root = tempfile::tempdir().context("creating a folder for the files of a commit")?;

        for (path, contents) in paths.iter().zip(git.read_file_contents(commit, &paths)?) {
            let Some(contents) = contents else {
                continue;
            };
            let destination = root.path().join(path);

            if let Some(folder) = destination.parent() {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("creating {}", folder.display()))?;
            }

            std::fs::write(&destination, contents)
                .with_context(|| format!("writing {}", destination.display()))?;
        }

        Ok(CommitTree { root })
    }

    /// The commit's own configuration and packages, read by the workers of `repository`.
    pub fn load(&self, repository: &Repository) -> Result<Repository> {
        repository.reman.with_root(self.root.path())?.load()
    }

    pub fn read_record(&self, repository: &Repository) -> Result<ReleaseRecord> {
        let reman = repository.reman.with_root(self.root.path())?;
        let mut readers = Vec::<(usize, Language, Option<Arc<PackageManager>>)>::new();

        for (index, workspace) in repository.workspaces.iter().enumerate() {
            if workspace.language.version_source() != VersionSource::Manifest
                || !self.root.path().join(&workspace.path).is_dir()
            {
                continue;
            }

            let language = reman.languages().find(workspace.language.name())?;
            let package_manager = workspace
                .package_manager
                .as_ref()
                .map(|manager| {
                    reman
                        .languages()
                        .package_managers()
                        .iter()
                        .find(|other| other.name() == manager.name())
                        .cloned()
                        .with_context(|| format!("no worker serves {}", manager.name()))
                })
                .transpose()?;

            readers.push((index, language, package_manager));
        }

        let packages = Repository::read_packages(
            &reman,
            &readers
                .iter()
                .map(|(index, language, package_manager)| WorkspaceReader {
                    path: &repository.workspaces[*index].path,
                    language,
                    package_manager: package_manager.as_ref(),
                })
                .collect::<Vec<_>>(),
        )?;
        let mut versions = IndexMap::new();

        for (_, node) in repository.projects() {
            let Some(reader_index) = readers
                .iter()
                .position(|(index, ..)| *index == node.workspace)
            else {
                continue;
            };
            let version = packages[reader_index]
                .iter()
                .find(|package| package.path == node.package.path)
                .and_then(|package| package.version.clone());

            if let Some(version) = version {
                versions.insert(node.id.clone(), version);
            }
        }

        Ok(ReleaseRecord {
            versions,
            ..ReleaseRecord::default()
        })
    }
}
