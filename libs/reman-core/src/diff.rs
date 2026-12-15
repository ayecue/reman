use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use indexmap::IndexMap;
use reman_es_core::{GlobMatcher, PathExt, Scope};
use reman_worker_manager::WorkerLock;

use crate::changes::ReleaseHistory;
use crate::config;
use crate::language::Language;
use crate::package_manager::{LockChange, PackageManager};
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
        let Some(record) = repository.changes().record()? else {
            return git.head();
        };
        let mut history = ReleaseHistory::read(repository, &git)?;
        let starts = history.find_release_starts(&record)?;

        match history.find_last_release(&starts)? {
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
        let locks = Self::list_locks(repository)?;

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
        let mut locks_with_diff = Vec::new();

        for file in git.diff_paths(&base)? {
            if file.starts_with(&changes_folder)
                || file
                    .file_name()
                    .is_some_and(|name| name == config::FILE_NAME)
                || file == Path::new(WorkerLock::FILE_NAME)
                || tree.is_build_output(&file)
            {
                continue;
            }

            if locks.contains_key(&file) {
                locks_with_diff.push(file);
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

        let mut comparisons =
            IndexMap::<&str, (&Arc<PackageManager>, Vec<(PathBuf, String, String)>)>::new();

        for (lock, before) in locks_with_diff
            .iter()
            .zip(git.read_files(&base, &locks_with_diff)?)
        {
            let after = std::fs::read_to_string(repository.root.join(lock)).ok();
            let (Some(before), Some(after)) = (before, after) else {
                continue;
            };
            let (manager, _) = locks[lock];

            comparisons
                .entry(manager.name())
                .or_insert_with(|| (manager, Vec::new()))
                .1
                .push((lock.clone(), before, after));
        }

        for (manager, comparisons) in comparisons.into_values() {
            let changes = manager.read_lock_changes(&comparisons)?;

            for ((lock, _, _), changes) in comparisons.iter().zip(changes) {
                diff.add_lock(repository, lock, changes, locks[lock].1);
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

    fn list_locks(
        repository: &Repository,
    ) -> Result<BTreeMap<PathBuf, (&Arc<PackageManager>, &Language)>> {
        let mut manager_workspaces =
            IndexMap::<(&str, &str), (&Arc<PackageManager>, &Language, Vec<PathBuf>)>::new();

        for workspace in &repository.workspaces {
            if let Some(manager) = workspace.lock_manager() {
                manager_workspaces
                    .entry((workspace.language.name(), manager.name()))
                    .or_insert_with(|| (manager, &workspace.language, Vec::new()))
                    .2
                    .push(workspace.path.clone());
            }
        }

        let mut locks = BTreeMap::new();

        for (manager, language, workspaces) in manager_workspaces.into_values() {
            for lock in manager.list_lock_files(&workspaces)?.into_iter().flatten() {
                locks.insert(lock, (manager, language));
            }
        }

        Ok(locks)
    }

    fn add_lock(
        &mut self,
        repository: &Repository,
        lock: &Path,
        changes: Vec<LockChange>,
        language: &Language,
    ) {
        let mut nodes = BTreeSet::new();

        for change in changes {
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
    }
}
