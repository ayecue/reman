use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use reman_es_core::PathExt;

use super::ReleaseRecord;
use crate::checkout::{Checkout, CommitId, FileSpan};
use crate::repository::Repository;

/// `version_base` is the commit whose record has the version before the release; `change_base` is the last release that
/// changed the project's version in the record or consumed a change file naming it.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ReleaseStart {
    pub version_base: String,
    pub change_base: String,
}

/// First-parent history treats a merge into the main branch as one release commit. Editing entries of other projects
/// does not change a project's release.
pub struct ReleaseHistory<'a> {
    repository: &'a Repository,
    git: &'a Checkout,
    path: PathBuf,
    /// Newest first.
    spans: Vec<FileSpan>,
    span_records: BTreeMap<usize, Option<ReleaseRecord>>,
    commit_records: BTreeMap<String, Option<ReleaseRecord>>,
}

impl<'a> ReleaseHistory<'a> {
    pub fn read(repository: &'a Repository, git: &'a Checkout) -> Result<Self> {
        let path = repository.changes().record_path();

        Ok(ReleaseHistory {
            repository,
            git,
            spans: git.read_file_history("HEAD", &path)?,
            path,
            span_records: BTreeMap::new(),
            commit_records: BTreeMap::new(),
        })
    }

    pub fn find_release_starts(
        &mut self,
        record: &ReleaseRecord,
    ) -> Result<BTreeMap<usize, ReleaseStart>> {
        let repository = self.repository;
        let mut starts = BTreeMap::new();

        for (index, node) in repository.projects() {
            if let Some(version) = record.versions.get(&node.id)
                && let Some(start) = self.find_version_start(&node.id, version)?
            {
                starts.insert(index, start);
            }
        }

        self.include_change_file_releases(&mut starts)?;

        Ok(starts)
    }

    pub fn find_last_release(
        &self,
        starts: &BTreeMap<usize, ReleaseStart>,
    ) -> Result<Option<String>> {
        let change_bases = starts
            .values()
            .map(|start| &start.change_base)
            .collect::<BTreeSet<_>>();
        let mut last_release: Option<&String> = None;

        for change_base in change_bases {
            last_release = match last_release {
                Some(newest) if !self.git.is_ancestor(newest, change_base)? => Some(newest),
                _ => Some(change_base),
            };
        }

        Ok(last_release.cloned())
    }

    /// The release commits after `version_base`, oldest first.
    pub fn find_release_commits_since(&self, version_base: &str) -> Vec<String> {
        let newer_spans = self
            .spans
            .iter()
            .position(|span| span.newest == version_base || span.oldest == version_base)
            .unwrap_or(0);

        self.spans[..newer_spans]
            .iter()
            .rev()
            .map(|span| span.oldest.clone())
            .collect()
    }

    pub fn read_record(&mut self, commit: &str) -> Result<Option<&ReleaseRecord>> {
        if !self.commit_records.contains_key(commit) {
            let record = self
                .git
                .read_file(commit, &self.path)?
                .map(|text| {
                    ReleaseRecord::parse(
                        &text,
                        &format!("{} at {}", self.path.to_slash(), CommitId::short(commit)),
                    )
                })
                .transpose()?;

            self.commit_records.insert(commit.to_owned(), record);
        }

        Ok(self.commit_records[commit].as_ref())
    }

    fn find_version_start(&mut self, id: &str, version: &str) -> Result<Option<ReleaseStart>> {
        let start = |version_base: &str, change_base: &str| {
            Some(ReleaseStart {
                version_base: version_base.to_owned(),
                change_base: change_base.to_owned(),
            })
        };
        let Some(head) = self.spans.first() else {
            return Ok(None);
        };
        let head = head.newest.clone();

        match self.read_version(0, id)? {
            Some(head_version) if head_version == version => {}
            Some(_) => return Ok(start(&head, &head)),
            None => return Ok(None),
        }

        for index in 1..self.spans.len() {
            let commit = self.spans[index - 1].oldest.clone();
            let parent_version = self.read_version(index, id)?;

            if parent_version.as_deref() != Some(version) {
                return Ok(match parent_version {
                    Some(_) => start(&self.spans[index].newest, &commit),
                    None => start(&commit, &commit),
                });
            }
        }

        let root = self.spans[self.spans.len() - 1].oldest.clone();

        Ok(start(&root, &root))
    }

    fn include_change_file_releases(
        &mut self,
        starts: &mut BTreeMap<usize, ReleaseStart>,
    ) -> Result<()> {
        let mut nodes_by_change_base = BTreeMap::<String, BTreeSet<usize>>::new();

        for (index, start) in starts.iter() {
            nodes_by_change_base
                .entry(start.change_base.clone())
                .or_default()
                .insert(*index);
        }

        for (change_base, nodes) in nodes_by_change_base {
            for file in self
                .repository
                .changes()
                .release_files_since(self.git, &change_base)?
            {
                let mut nodes_in_file = Vec::new();

                for name in file.levels.keys() {
                    if let Some(node) = self.repository.find_node(name)?
                        && nodes.contains(&node)
                    {
                        nodes_in_file.push(node);
                    }
                }

                if nodes_in_file.is_empty() {
                    continue;
                }

                let Some(commit) = self.find_consumption_commit(&file.path)? else {
                    continue;
                };

                for start in starts
                    .iter_mut()
                    .filter(|(node, _)| nodes_in_file.contains(node))
                    .map(|(_, start)| start)
                {
                    if self.git.is_ancestor(&start.change_base, &commit)? {
                        start.change_base.clone_from(&commit);
                    }
                }
            }
        }

        Ok(())
    }

    /// `None` while the change file is uncommitted.
    fn find_consumption_commit(&self, path: &Path) -> Result<Option<String>> {
        let spans = self.git.read_file_history("HEAD", path)?;

        Ok(spans
            .iter()
            .take_while(|span| span.text.is_some())
            .last()
            .map(|span| span.oldest.clone()))
    }

    fn read_version(&mut self, span: usize, id: &str) -> Result<Option<String>> {
        Ok(self
            .read_span(span)?
            .and_then(|record| record.versions.get(id).cloned()))
    }

    fn read_span(&mut self, span: usize) -> Result<Option<&ReleaseRecord>> {
        if !self.span_records.contains_key(&span) {
            let FileSpan { newest, text, .. } = &self.spans[span];
            let record = text
                .as_deref()
                .map(|text| {
                    ReleaseRecord::parse(
                        text,
                        &format!("{} at {}", self.path.to_slash(), CommitId::short(newest)),
                    )
                })
                .transpose()?;

            self.span_records.insert(span, record);
        }

        Ok(self.span_records[&span].as_ref())
    }
}
