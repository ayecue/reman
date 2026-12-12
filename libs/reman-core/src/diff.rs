use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use reman_es_core::{GlobMatcher, PathExt, Scope};
use reman_pm_core::{LockChange, LockFileHandler};
use reman_vcs_core::Checkout;

use crate::config;
use crate::language::Language;
use crate::repository::Repository;

#[derive(Debug, Default)]
pub struct Diff {
    pub base: String,
    pub release_files: BTreeMap<usize, Vec<PathBuf>>,
    pub files: BTreeMap<usize, Vec<PathBuf>>,
    pub orphans: Vec<PathBuf>,
}

impl Diff {
    pub fn find_release_base(repository: &Repository) -> Result<String> {
        let git = repository.open_checkout()?;

        match git.last_commit_of(&repository.changes().record_path())? {
            Some(commit) => Ok(commit),
            None => git.head(),
        }
    }

    pub fn from_revision(repository: &Repository, revision: Option<&str>) -> Result<Diff> {
        let git = repository.open_checkout()?;
        let base = match revision {
            Some(revision) if !revision.is_empty() => git.resolve(revision)?,
            _ => Self::find_release_base(repository)?,
        };
        let changes_folder = repository.changes().path().to_path_buf();
        let mut locks = BTreeMap::new();

        for workspace in &repository.workspaces {
            if let Some(files) = workspace.lock_file_handler() {
                for lock in files.lock_files(&workspace.path)? {
                    locks.insert(lock, (files, &workspace.language));
                }
            }
        }

        let tree = repository.tree();
        let skips = repository
            .nodes
            .iter()
            .map(|node| GlobMatcher::new(node.skip()))
            .collect::<Result<Vec<_>>>()?;
        let mut diff = Diff {
            base: base.clone(),
            ..Diff::default()
        };

        for file in git.diff_paths(&base)? {
            if file.starts_with(&changes_folder)
                || file
                    .file_name()
                    .is_some_and(|name| name == config::FILE_NAME)
                || tree.is_build_output(&file)
            {
                continue;
            }

            if let Some(&(files, language)) = locks.get(&file) {
                diff.add_lock(repository, &*git, &file, files, language)?;
            } else if let Some(node) = repository.owner(&file) {
                let inside = file
                    .strip_prefix(repository.nodes[node].path())
                    .unwrap_or(&file)
                    .to_slash();

                if file != repository.nodes[node].changelog() {
                    diff.add(node, &file, !skips[node].matches(&inside));
                }
            } else {
                diff.add_input(repository, file);
            }
        }

        for files in diff
            .release_files
            .values_mut()
            .chain(diff.files.values_mut())
        {
            files.sort();
            files.dedup();
        }

        Ok(diff)
    }

    pub fn impact(&self, repository: &Repository) -> BTreeSet<usize> {
        repository
            .collect_dependent_closure(self.files.keys().copied(), &[Scope::Normal, Scope::Dev])
    }

    fn add(&mut self, node: usize, file: &Path, is_release_file: bool) {
        self.files.entry(node).or_default().push(file.to_owned());

        if is_release_file {
            self.release_files
                .entry(node)
                .or_default()
                .push(file.to_owned());
        }
    }

    fn add_input(&mut self, repository: &Repository, file: PathBuf) {
        let readers = repository
            .inputs
            .iter()
            .filter(|input| file.starts_with(&input.path))
            .collect::<Vec<_>>();

        for input in &readers {
            self.add(input.node, &file, input.scope == Scope::Normal);
        }

        if readers.is_empty() {
            self.orphans.push(file);
        }
    }

    fn add_lock(
        &mut self,
        repository: &Repository,
        git: &dyn Checkout,
        lock: &Path,
        files: &dyn LockFileHandler,
        language: &Language,
    ) -> Result<()> {
        let before = git.show(&self.base, lock)?;
        let after = std::fs::read_to_string(repository.root.join(lock)).ok();
        let (Some(before), Some(after)) = (before, after) else {
            return Ok(());
        };
        let mut nodes = BTreeSet::new();

        for change in files.lock_changes(lock, &before, &after)? {
            let node = match change {
                LockChange::Folder(folder) => repository
                    .nodes
                    .iter()
                    .position(|node| node.path() == folder),
                LockChange::Package(name) => repository
                    .nodes
                    .iter()
                    .position(|node| node.language == *language && node.name == name),
            };

            nodes.extend(node);
        }

        for node in nodes {
            self.add(node, lock, true);
        }

        Ok(())
    }
}
