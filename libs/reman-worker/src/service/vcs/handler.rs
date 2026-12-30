use std::collections::BTreeMap;

use duplex_channel::ResponseWriter;
use reman_es_core::{PathExt, SlashPath};
use reman_protocol_provider::vcs_provider::{
    Ancestry, ChangedPaths, CheckAncestors, Failure, FileContents, FileHistorySpan, FileText,
    FindLastCommits, LastCommit, ReadChangedPaths, ReadCheckout, ReadCheckoutResponse,
    ReadFileContents, ReadFileHistory, ReadFiles, ReadIndex, ReadIndexResponse, ReadTags,
    ReadTagsResponse, ResolveRevisions, ResolveRevisionsResponse,
};
use reman_schema::reman::{Checkout, FileSpan};
use reman_vcs_core::VersionControl;

use super::super::session::SessionFolder;
use super::super::set::ServiceSet;

pub(super) struct VcsHandler {
    pub(super) version_controls: ServiceSet<dyn VersionControl>,
    pub(super) folder: SessionFolder,
    pub(super) checkouts: BTreeMap<String, Box<dyn reman_vcs_core::Checkout>>,
}

type Outcome<T> = Result<T, Failure>;

impl VcsHandler {
    pub(super) fn with_checkout<T>(
        &mut self,
        name: &str,
        read: impl FnOnce(&dyn reman_vcs_core::Checkout) -> anyhow::Result<T>,
    ) -> Outcome<T> {
        if !self.checkouts.contains_key(name) {
            let checkout = self
                .version_controls
                .find(name)?
                .open(self.folder.read()?)?;

            self.checkouts.insert(name.to_owned(), checkout);
        }

        read(&*self.checkouts[name]).map_err(Failure::from)
    }

    pub(super) fn read_checkout(
        &mut self,
        message: &ReadCheckout<'_>,
    ) -> Outcome<ReadCheckoutResponse> {
        self.with_checkout(&message.version_control, |checkout| {
            Ok(ReadCheckoutResponse {
                checkout: Checkout {
                    workdir: checkout.workdir()?.to_string_lossy().into_owned(),
                    head: checkout.head()?,
                    status: checkout
                        .status()?
                        .iter()
                        .map(|path| path.to_slash())
                        .collect(),
                    remote_url: checkout.remote_url(),
                },
            })
        })
    }

    pub(super) fn resolve_revisions(
        &mut self,
        message: &ResolveRevisions<'_>,
    ) -> Outcome<ResolveRevisionsResponse> {
        self.with_checkout(&message.version_control, |checkout| {
            Ok(ResolveRevisionsResponse {
                commits: message
                    .revisions
                    .iter()
                    .map(|revision| checkout.resolve(revision))
                    .collect::<anyhow::Result<_>>()?,
            })
        })
    }

    pub(super) fn check_ancestors(
        &mut self,
        message: &CheckAncestors<'_>,
        writer: &ResponseWriter<Ancestry>,
    ) -> Outcome<()> {
        self.with_checkout(&message.version_control, |checkout| {
            for pair in message.pairs.iter() {
                writer.send(Ancestry {
                    is_ancestor: checkout.is_ancestor(&pair.ancestor, &pair.descendant)?,
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn find_last_commits(
        &mut self,
        message: &FindLastCommits<'_>,
        writer: &ResponseWriter<LastCommit>,
    ) -> Outcome<()> {
        self.with_checkout(&message.version_control, |checkout| {
            for path in message.paths.iter() {
                writer.send(LastCommit {
                    commit: checkout.last_commit_of(&path.to_native_path())?,
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn read_changed_paths(
        &mut self,
        message: &ReadChangedPaths<'_>,
        writer: &ResponseWriter<ChangedPaths>,
    ) -> Outcome<()> {
        self.with_checkout(&message.version_control, |checkout| {
            for base in message.bases.iter() {
                writer.send(ChangedPaths {
                    paths: checkout
                        .diff_paths(base)?
                        .iter()
                        .map(|path| path.to_slash())
                        .collect(),
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn read_files(
        &mut self,
        message: &ReadFiles<'_>,
        writer: &ResponseWriter<FileText>,
    ) -> Outcome<()> {
        self.with_checkout(&message.version_control, |checkout| {
            for path in message.paths.iter() {
                writer.send(FileText {
                    text: checkout.show(&message.revision, &path.to_native_path())?,
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn read_file_contents(
        &mut self,
        message: &ReadFileContents<'_>,
        writer: &ResponseWriter<FileContents>,
    ) -> Outcome<()> {
        self.with_checkout(&message.version_control, |checkout| {
            for path in message.paths.iter() {
                writer.send(FileContents {
                    contents: checkout
                        .read(&message.revision, &path.to_native_path())?
                        .map(Into::into),
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn read_file_history(
        &mut self,
        message: &ReadFileHistory<'_>,
        writer: &ResponseWriter<FileHistorySpan>,
    ) -> Outcome<()> {
        self.with_checkout(&message.version_control, |checkout| {
            for span in checkout.file_history(&message.revision, &message.path.to_native_path())? {
                writer.send(FileHistorySpan {
                    span: FileSpan {
                        newest: span.newest,
                        oldest: span.oldest,
                        text: span.text,
                    },
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn read_tags(&mut self, message: &ReadTags<'_>) -> Outcome<ReadTagsResponse> {
        self.with_checkout(&message.version_control, |checkout| {
            Ok(ReadTagsResponse {
                commits: message
                    .tags
                    .iter()
                    .map(|tag| checkout.tag_commit(tag))
                    .collect::<anyhow::Result<_>>()?,
            })
        })
    }

    pub(super) fn read_index(&mut self, message: &ReadIndex<'_>) -> Outcome<ReadIndexResponse> {
        self.with_checkout(&message.version_control, |checkout| {
            Ok(ReadIndexResponse {
                presence: message
                    .paths
                    .iter()
                    .map(|path| checkout.is_tracked(&path.to_native_path()))
                    .collect::<anyhow::Result<_>>()?,
            })
        })
    }
}
