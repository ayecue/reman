use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::{Context, Result};
use reman_es_core::{PathExt, VersionSource};

use super::Check;
use super::pull_request::VersionComparison;
use crate::changes::ReleaseRecord;
use crate::checkout::{Checkout, CommitId, FileSpan};
use crate::diff::Diff;
use crate::release::plan::Change;

const FIX: &str = "run `reman release prepare` in a pull request";

#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct ReleaseStart {
    version_base: String,
    change_base: String,
}

/// The release record along the first-parent history of `HEAD`, read in one call.
struct RecordHistory {
    path: PathBuf,
    spans: Vec<FileSpan>,
    records: BTreeMap<usize, Option<ReleaseRecord>>,
}

impl Check<'_> {
    pub(super) fn check_release_readiness(&mut self, next_release: Vec<Change>) -> Result<()> {
        let folder = self.repository.changes();
        let record_path = folder.record_path();

        self.check_next_release_changes(&next_release);

        let Some(record) = folder.record()? else {
            self.report.errors.push(format!(
                "{} is missing: `reman init` writes it",
                record_path.to_slash()
            ));

            return Ok(());
        };
        let record_matches = self.check_record_versions(&record);
        let git = self.repository.open_checkout()?;
        let mut records = RecordHistory {
            spans: git.read_file_history("HEAD", &record_path)?,
            path: record_path,
            records: BTreeMap::new(),
        };
        let mut starts = BTreeMap::<ReleaseStart, BTreeSet<usize>>::new();

        for (index, node) in self.repository.projects() {
            if let Some(record_version) = record.versions.get(&node.id)
                && let Some(start) = records.find_release_start(&node.id, record_version)?
            {
                starts.entry(start).or_default().insert(index);
            }
        }

        for (start, nodes) in starts {
            let nodes = nodes.intersection(&record_matches).copied().collect();
            let version_record = records.read(&start.version_base)?.cloned();

            self.check_versions_since(&git, &start.version_base, version_record.as_ref(), &nodes)?;

            let change_record = records.read(&start.change_base)?.cloned();

            self.check_changes_since(
                &git,
                &start.change_base,
                change_record.as_ref(),
                &nodes,
                &next_release,
            )?;
        }

        Ok(())
    }

    fn check_record_versions(&mut self, record: &ReleaseRecord) -> BTreeSet<usize> {
        let record_path = self.repository.changes().record_path().to_slash();
        let mut record_matches = BTreeSet::new();

        for (index, node) in self.repository.projects() {
            if node.language.version_source() != VersionSource::Manifest {
                record_matches.insert(index);

                continue;
            }

            let Some(version) = &node.package.version else {
                continue;
            };
            let id = &node.id;

            match record.versions.get(id) {
                Some(record_version) if record_version == version => {
                    record_matches.insert(index);
                }
                Some(record_version) => self.report.errors.push(format!(
                    "{id} is {version}, but {record_path} records {record_version}: {FIX}"
                )),
                None => self.report.errors.push(format!(
                    "{id} is {version}, but {record_path} doesn't record it: {FIX}"
                )),
            }
        }

        record_matches
    }

    fn check_versions_since(
        &mut self,
        git: &Checkout,
        start: &str,
        start_record: Option<&ReleaseRecord>,
        nodes: &BTreeSet<usize>,
    ) -> Result<()> {
        let folder = self.repository.changes();
        let Some(release_changes) =
            self.resolve_changes(folder.release_files_since(git, start), true)
        else {
            return Ok(());
        };
        let comparison = VersionComparison {
            base: CommitId::short(start),
            changes: "the change files consumed since",
            fix: FIX.to_owned(),
        };

        if let Some(plan) = self.create_plan(&release_changes, start_record) {
            self.check_version_raises(&comparison, &plan, start_record, nodes)?;
        }

        Ok(())
    }

    fn check_changes_since(
        &mut self,
        git: &Checkout,
        start: &str,
        start_record: Option<&ReleaseRecord>,
        nodes: &BTreeSet<usize>,
        next_release: &[Change],
    ) -> Result<()> {
        let folder = self.repository.changes();
        let Some(release_changes) =
            self.resolve_changes(folder.release_files_since(git, start), true)
        else {
            return Ok(());
        };
        let raises = self.find_raises(start_record);
        let raise_files = self.find_raise_files(git, start, &raises);
        let diff = Diff::from_revision(self.repository, Some(start))?;
        let nodes_in_changes = release_changes
            .iter()
            .chain(next_release)
            .flat_map(|change| change.levels.iter().map(|(node, _)| *node))
            .collect::<BTreeSet<_>>();

        for node in nodes.difference(&nodes_in_changes) {
            let files = diff
                .release_files
                .get(node)
                .into_iter()
                .flatten()
                .filter(|file| !raise_files.contains(*file))
                .cloned()
                .collect::<Vec<_>>();

            if files.is_empty() {
                continue;
            }

            let id = &self.repository.nodes[*node].id;

            self.report.errors.push(format!(
                "{id} changed since its release ({}: {}) but no change file names it: name it in a pull request (`reman change {id}:<level>`) and, unless the level is `none`, run `reman release prepare` there",
                CommitId::short(start),
                Self::describe_files(&files),
            ));
        }

        Ok(())
    }
}

impl RecordHistory {
    /// First-parent history makes a merge into the main branch one release commit.
    fn find_release_start(&mut self, id: &str, version: &str) -> Result<Option<ReleaseStart>> {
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

    fn read_version(&mut self, span: usize, id: &str) -> Result<Option<String>> {
        Ok(self
            .read_span(span)?
            .and_then(|record| record.versions.get(id).cloned()))
    }

    /// The record at a commit that starts or ends a span.
    fn read(&mut self, commit: &str) -> Result<Option<&ReleaseRecord>> {
        let span = self
            .spans
            .iter()
            .position(|span| span.newest == commit || span.oldest == commit)
            .with_context(|| {
                format!(
                    "{} is no commit of the history of {}",
                    CommitId::short(commit),
                    self.path.to_slash()
                )
            })?;

        self.read_span(span)
    }

    fn read_span(&mut self, span: usize) -> Result<Option<&ReleaseRecord>> {
        if !self.records.contains_key(&span) {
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

            self.records.insert(span, record);
        }

        Ok(self.records[&span].as_ref())
    }
}
