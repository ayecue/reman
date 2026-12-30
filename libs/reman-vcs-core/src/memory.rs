use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Context, Result, anyhow};

use super::{Checkout, FileSpan, VersionControl};

type Snapshot = BTreeMap<PathBuf, Vec<u8>>;

#[derive(Clone)]
pub struct MemoryVcs {
    state: Arc<Mutex<MemoryVcsState>>,
}

struct MemoryVcsState {
    worktree: PathBuf,
    commits: Vec<MemoryCommit>,
    tags: BTreeMap<String, usize>,
    remote_url: Option<String>,
}

struct MemoryCommit {
    id: String,
    parent: Option<usize>,
    files: Snapshot,
}

pub struct MemoryCheckout {
    vcs: MemoryVcs,
    prefix: PathBuf,
}

impl MemoryVcs {
    pub const NAME: &str = "memory";

    pub fn new(worktree: &Path) -> Self {
        MemoryVcs {
            state: Arc::new(Mutex::new(MemoryVcsState {
                worktree: worktree.to_owned(),
                commits: Vec::new(),
                tags: BTreeMap::new(),
                remote_url: None,
            })),
        }
    }

    pub fn commit(&self) -> Result<String> {
        let mut state = self.lock();
        let files = Self::read_snapshot(&state.worktree)?;
        let index = state.commits.len();
        let id = format!(
            "{:016x}{:024x}",
            (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15),
            0
        );

        state.commits.push(MemoryCommit {
            id: id.clone(),
            parent: index.checked_sub(1),
            files,
        });

        Ok(id)
    }

    pub fn tag(&self, name: &str) -> Result<()> {
        let mut state = self.lock();
        let head = state
            .commits
            .len()
            .checked_sub(1)
            .context("no commit to tag")?;

        state.tags.insert(name.to_owned(), head);

        Ok(())
    }

    pub fn set_remote_url(&self, url: &str) {
        self.lock().remote_url = Some(url.to_owned());
    }

    fn lock(&self) -> MutexGuard<'_, MemoryVcsState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn read_snapshot(worktree: &Path) -> Result<Snapshot> {
        let mut files = Snapshot::new();
        let mut folders = vec![worktree.to_owned()];

        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder)? {
                let entry = entry?;
                let path = entry.path();

                if entry.file_type()?.is_dir() {
                    if entry.file_name() != ".git" {
                        folders.push(path);
                    }
                } else if let Ok(relative) = path.strip_prefix(worktree) {
                    files.insert(relative.to_owned(), std::fs::read(&path)?);
                }
            }
        }

        Ok(files)
    }
}

impl VersionControl for MemoryVcs {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn open(&self, folder: &Path) -> Result<Box<dyn Checkout>> {
        let worktree = std::fs::canonicalize(&self.lock().worktree)?;
        let folder = std::fs::canonicalize(folder)?;
        let prefix = folder
            .strip_prefix(&worktree)
            .map_err(|_| anyhow!("{} is in no checkout", folder.display()))?
            .to_owned();

        Ok(Box::new(MemoryCheckout {
            vcs: self.clone(),
            prefix,
        }))
    }
}

impl MemoryCheckout {
    fn index_of(&self, state: &MemoryVcsState, revision: &str) -> Result<usize> {
        self.find_index(state, revision)?
            .with_context(|| format!("`{revision}` names no commit"))
    }

    fn find_index(&self, state: &MemoryVcsState, revision: &str) -> Result<Option<usize>> {
        let (name, parent_count) = match revision.split_once('~') {
            Some((name, count)) => (name, count.parse::<usize>()?),
            None => (revision, 0),
        };
        let tag = name.strip_prefix("refs/tags/").unwrap_or(name);
        let start = match name {
            "HEAD" => state.commits.len().checked_sub(1),
            _ => state.tags.get(tag).copied().or_else(|| {
                state
                    .commits
                    .iter()
                    .position(|commit| name.len() >= 4 && commit.id.starts_with(name))
            }),
        };
        let Some(mut index) = start else {
            return Ok(None);
        };

        for _ in 0..parent_count {
            let Some(parent) = state.commits[index].parent else {
                return Ok(None);
            };

            index = parent;
        }

        Ok(Some(index))
    }

    fn collect_files(files: &Snapshot, path: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        files
            .iter()
            .filter(|(file, _)| file.starts_with(path))
            .map(|(file, contents)| (file.clone(), contents.clone()))
            .collect()
    }

    fn worktree_files(&self, state: &MemoryVcsState) -> Result<Snapshot> {
        MemoryVcs::read_snapshot(&state.worktree)
    }

    fn compare(&self, before: &Snapshot, after: &Snapshot) -> Vec<PathBuf> {
        let mut files = before
            .keys()
            .chain(after.keys())
            .filter(|file| before.get(*file) != after.get(*file))
            .filter_map(|file| file.strip_prefix(&self.prefix).ok().map(Path::to_path_buf))
            .collect::<Vec<_>>();

        files.sort();
        files.dedup();

        files
    }
}

impl Checkout for MemoryCheckout {
    fn workdir(&self) -> Result<PathBuf> {
        Ok(self.vcs.lock().worktree.clone())
    }

    fn resolve(&self, revision: &str) -> Result<Option<String>> {
        let state = self.vcs.lock();

        Ok(self
            .find_index(&state, revision)?
            .map(|index| state.commits[index].id.clone()))
    }

    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool> {
        let state = self.vcs.lock();
        let ancestor = self.index_of(&state, ancestor)?;
        let mut index = Some(self.index_of(&state, descendant)?);

        while let Some(current) = index {
            if current == ancestor {
                return Ok(true);
            }

            index = state.commits[current].parent;
        }

        Ok(false)
    }

    fn last_commit_of(&self, path: &Path) -> Result<Option<String>> {
        let state = self.vcs.lock();
        let path = self.prefix.join(path);
        let mut index = state.commits.len().checked_sub(1);

        while let Some(current) = index {
            let commit = &state.commits[current];
            let files = Self::collect_files(&commit.files, &path);
            let changes_path = match commit.parent {
                None => !files.is_empty(),
                Some(parent) => Self::collect_files(&state.commits[parent].files, &path) != files,
            };

            if changes_path {
                return Ok(Some(commit.id.clone()));
            }

            index = commit.parent;
        }

        Ok(None)
    }

    fn diff_paths(&self, base: &str) -> Result<Vec<PathBuf>> {
        let state = self.vcs.lock();
        let base = &state.commits[self.index_of(&state, base)?].files;

        Ok(self.compare(base, &self.worktree_files(&state)?))
    }

    fn show(&self, revision: &str, path: &Path) -> Result<Option<String>> {
        Ok(self
            .read(revision, path)?
            .map(|contents| String::from_utf8_lossy(&contents).into_owned()))
    }

    fn read(&self, revision: &str, path: &Path) -> Result<Option<Vec<u8>>> {
        let state = self.vcs.lock();
        let commit = &state.commits[self.index_of(&state, revision)?];

        Ok(commit.files.get(&self.prefix.join(path)).cloned())
    }

    fn file_history(&self, revision: &str, path: &Path) -> Result<Vec<FileSpan>> {
        let state = self.vcs.lock();
        let path = self.prefix.join(path);
        let mut spans = Vec::<FileSpan>::new();
        let mut index = Some(self.index_of(&state, revision)?);

        while let Some(current) = index {
            let commit = &state.commits[current];
            let text = commit
                .files
                .get(&path)
                .map(|contents| String::from_utf8_lossy(contents).into_owned());

            match spans.last_mut() {
                Some(span) if span.text == text => span.oldest = commit.id.clone(),
                _ => spans.push(FileSpan {
                    newest: commit.id.clone(),
                    oldest: commit.id.clone(),
                    text,
                }),
            }

            index = commit.parent;
        }

        Ok(spans)
    }

    fn tag_commit(&self, tag: &str) -> Result<Option<String>> {
        let state = self.vcs.lock();

        Ok(state
            .tags
            .get(tag)
            .map(|index| state.commits[*index].id.clone()))
    }

    fn status(&self) -> Result<Vec<PathBuf>> {
        let state = self.vcs.lock();
        let empty = Snapshot::new();
        let head = state.commits.last().map_or(&empty, |commit| &commit.files);

        Ok(self.compare(head, &self.worktree_files(&state)?))
    }

    fn is_tracked(&self, path: &Path) -> Result<bool> {
        let state = self.vcs.lock();

        Ok(state
            .commits
            .last()
            .is_some_and(|commit| commit.files.contains_key(&self.prefix.join(path))))
    }

    fn remote_url(&self) -> Option<String> {
        self.vcs.lock().remote_url.clone()
    }
}
