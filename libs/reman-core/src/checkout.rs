use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use reman_es_core::{PathExt, SlashPath};
use reman_protocol_client::vcs_client::{
    self, CheckAncestors, FindLastCommits, ReadChangedPaths, ReadCheckout, ReadFileContents,
    ReadFileHistory, ReadFiles, ReadIndex, ReadTags, ResolveRevisions,
};
use reman_schema::reman::CommitPair;
use reman_worker_manager::WorkerKind;

use crate::worker::WorkerHandle;

/// Revisions are commit IDs or names; paths are repository-relative. Reads are cached for a run because reman
/// does not commit and writes the working tree only at its end.
pub struct Checkout {
    name: String,
    worker: WorkerHandle,
}

#[derive(Clone, Debug)]
pub struct CheckoutState {
    pub workdir: PathBuf,
    /// `None` before the first commit.
    pub head: Option<String>,
    /// Includes untracked files.
    pub status: Vec<PathBuf>,
    pub remote_url: Option<String>,
}

/// Consecutive first-parent commits in which a file has one text, from `newest` back to `oldest`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileSpan {
    pub newest: String,
    pub oldest: String,
    pub text: Option<String>,
}

pub struct CommitId;

impl Checkout {
    pub fn new(name: &str, worker: WorkerHandle) -> Self {
        Checkout {
            name: name.to_owned(),
            worker,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn read_state(&self) -> Result<CheckoutState> {
        let checkout = self
            .worker
            .call::<vcs_client::Reman, _, _>(ReadCheckout {
                version_control: self.name.clone().into(),
            })?
            .checkout;

        Ok(CheckoutState {
            workdir: PathBuf::from(checkout.workdir),
            head: checkout.head,
            status: Self::to_paths(&checkout.status),
            remote_url: checkout.remote_url,
        })
    }

    pub fn workdir(&self) -> Result<PathBuf> {
        Ok(self.read_state()?.workdir)
    }

    pub fn head(&self) -> Result<String> {
        self.resolve("HEAD")
            .context("the repository has no commit yet")
    }

    /// Includes untracked files.
    pub fn status(&self) -> Result<Vec<PathBuf>> {
        Ok(self.read_state()?.status)
    }

    pub fn remote_url(&self) -> Result<Option<String>> {
        Ok(self.read_state()?.remote_url)
    }

    pub fn resolve(&self, revision: &str) -> Result<String> {
        let commits = self
            .worker
            .call_reusable::<vcs_client::Reman, _, _>(ResolveRevisions {
                version_control: self.name.clone().into(),
                revisions: vec![revision.to_owned()].into(),
            })?
            .commits;

        match commits.as_slice() {
            [Some(commit)] => Ok(commit.clone()),
            [None] => bail!("`{revision}` names no commit"),
            _ => bail!(
                "the worker {} resolved no single revision",
                self.worker.name()
            ),
        }
    }

    pub fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool> {
        let ancestry = self
            .worker
            .collect_stream_reusable::<vcs_client::Reman, _, _>(CheckAncestors {
                version_control: self.name.clone().into(),
                pairs: vec![CommitPair {
                    ancestor: ancestor.to_owned(),
                    descendant: descendant.to_owned(),
                }]
                .into(),
            })?;

        match ancestry.as_slice() {
            [ancestry] => Ok(ancestry.is_ancestor),
            _ => bail!("the worker {} compared no single pair", self.worker.name()),
        }
    }

    pub fn last_commit_of(&self, path: &Path) -> Result<Option<String>> {
        let commits = self
            .worker
            .collect_stream_reusable::<vcs_client::Reman, _, _>(FindLastCommits {
                version_control: self.name.clone().into(),
                paths: vec![path.to_slash()].into(),
            })?;

        match <[_; 1]>::try_from(commits) {
            Ok([last]) => Ok(last.commit),
            Err(_) => bail!("the worker {} looked up no single path", self.worker.name()),
        }
    }

    /// Includes uncommitted changes.
    pub fn diff_paths(&self, base: &str) -> Result<Vec<PathBuf>> {
        let changes = self
            .worker
            .collect_stream_reusable::<vcs_client::Reman, _, _>(ReadChangedPaths {
                version_control: self.name.clone().into(),
                bases: vec![base.to_owned()].into(),
            })?;

        match changes.as_slice() {
            [changes] => Ok(Self::to_paths(&changes.paths)),
            _ => bail!("the worker {} compared no single base", self.worker.name()),
        }
    }

    /// In the order of `paths`; `None` where a path is absent at the revision.
    pub fn read_files(&self, revision: &str, paths: &[PathBuf]) -> Result<Vec<Option<String>>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }

        let texts = self
            .worker
            .collect_stream_reusable::<vcs_client::Reman, _, _>(ReadFiles {
                version_control: self.name.clone().into(),
                revision: revision.to_owned().into(),
                paths: paths
                    .iter()
                    .map(|path| path.to_slash())
                    .collect::<Vec<_>>()
                    .into(),
            })?
            .into_iter()
            .map(|file| file.text)
            .collect::<Vec<_>>();

        self.check_file_count(texts.len(), paths.len())?;

        Ok(texts)
    }

    /// The bytes of the files, in the order of `paths`; `None` where a path is absent at the revision. A worker that
    /// serves `reman-vcs` 2.0 only reads texts, so its bytes of other files are wrong.
    pub fn read_file_contents(
        &self,
        revision: &str,
        paths: &[PathBuf],
    ) -> Result<Vec<Option<Vec<u8>>>> {
        if !self.worker.serves_minor(WorkerKind::VersionControl, 1)? {
            return Ok(self
                .read_files(revision, paths)?
                .into_iter()
                .map(|text| text.map(String::into_bytes))
                .collect());
        }

        if paths.is_empty() {
            return Ok(Vec::new());
        }

        let contents = self
            .worker
            .collect_stream::<vcs_client::Reman, _, _>(ReadFileContents {
                version_control: self.name.clone().into(),
                revision: revision.to_owned().into(),
                paths: paths
                    .iter()
                    .map(|path| path.to_slash())
                    .collect::<Vec<_>>()
                    .into(),
            })?
            .into_iter()
            .map(|file| file.contents.map(|contents| contents.to_vec()))
            .collect::<Vec<_>>();

        self.check_file_count(contents.len(), paths.len())?;

        Ok(contents)
    }

    fn check_file_count(&self, count: usize, expected: usize) -> Result<()> {
        if count != expected {
            bail!(
                "the worker {} read {count} of {expected} files",
                self.worker.name()
            );
        }

        Ok(())
    }

    pub fn read_file(&self, revision: &str, path: &Path) -> Result<Option<String>> {
        Ok(self
            .read_files(revision, &[path.to_owned()])?
            .pop()
            .flatten())
    }

    /// Newest first.
    pub fn read_file_history(&self, revision: &str, path: &Path) -> Result<Vec<FileSpan>> {
        Ok(self
            .worker
            .collect_stream_reusable::<vcs_client::Reman, _, _>(ReadFileHistory {
                version_control: self.name.clone().into(),
                revision: revision.to_owned().into(),
                path: path.to_slash().into(),
            })?
            .into_iter()
            .map(|history| history.span)
            .map(|span| FileSpan {
                newest: span.newest,
                oldest: span.oldest,
                text: span.text,
            })
            .collect())
    }

    pub fn tag_commit(&self, tag: &str) -> Result<Option<String>> {
        let commits = self
            .worker
            .call_reusable::<vcs_client::Reman, _, _>(ReadTags {
                version_control: self.name.clone().into(),
                tags: vec![tag.to_owned()].into(),
            })?
            .commits;

        match <[_; 1]>::try_from(commits) {
            Ok([commit]) => Ok(commit),
            Err(_) => bail!("the worker {} read no single tag", self.worker.name()),
        }
    }

    pub fn is_in_index(&self, path: &Path) -> Result<bool> {
        let presence = self
            .worker
            .call::<vcs_client::Reman, _, _>(ReadIndex {
                version_control: self.name.clone().into(),
                paths: vec![path.to_slash()].into(),
            })?
            .presence;

        match presence.as_slice() {
            [is_in_index] => Ok(*is_in_index),
            _ => bail!("the worker {} looked up no single path", self.worker.name()),
        }
    }

    fn to_paths(paths: &[String]) -> Vec<PathBuf> {
        paths.iter().map(|path| path.to_native_path()).collect()
    }
}

impl CommitId {
    const SHORT_LENGTH: usize = 10;

    pub fn short(id: &str) -> &str {
        &id[..id.len().min(Self::SHORT_LENGTH)]
    }
}
