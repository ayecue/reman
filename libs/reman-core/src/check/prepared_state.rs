//! In pull-request versioning the main branch is always in a prepared state: no change file raises versions from
//! `pending`, every manifest version is the recorded one, and every change since a project's release is named by a
//! change file that release or a later one consumed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::Result;
use reman_es_core::{PathExt, VersionSource};
use reman_vcs_core::{Checkout, CommitId};

use super::Check;
use super::pull_request::Comparison;
use crate::changes::ReleaseRecord;
use crate::diff::Diff;
use crate::release::plan::Change;

const FIX: &str = "run `reman release prepare` in a pull request";

/// Where a project's release starts. `versions` is the commit before its release, whose record its version starts
/// from; `changes` is its release commit, after which its changes need change files of their own.
#[derive(Eq, Ord, PartialEq, PartialOrd)]
struct ReleaseStart {
    versions: String,
    changes: String,
}

/// The release records of the commits read, by commit.
struct RecordCache<'g> {
    git: &'g dyn Checkout,
    path: PathBuf,
    records: BTreeMap<String, Option<ReleaseRecord>>,
}

impl Check<'_> {
    pub(super) fn check_prepared_state(&mut self, next_release: Vec<Change>) -> Result<()> {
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
        let mut records = RecordCache {
            git: &*git,
            path: record_path,
            records: BTreeMap::new(),
        };
        let mut starts = BTreeMap::<ReleaseStart, BTreeSet<usize>>::new();

        for (index, node) in self.repository.projects() {
            if let Some(entry) = record.versions.get(&node.id)
                && let Some(start) = records.find_release_start(&node.id, entry)?
            {
                starts.entry(start).or_default().insert(index);
            }
        }

        for (start, nodes) in starts {
            let nodes = nodes.intersection(&record_matches).copied().collect();
            let version_record = records.read(&start.versions)?.cloned();

            self.check_versions_since(&*git, &start.versions, version_record.as_ref(), &nodes)?;

            let change_record = records.read(&start.changes)?.cloned();

            self.check_changes_since(
                &*git,
                &start.changes,
                change_record.as_ref(),
                &nodes,
                &next_release,
            )?;
        }

        Ok(())
    }

    /// Returns the projects whose version is the recorded one, and the projects versioned by their history.
    fn check_record_versions(&mut self, record: &ReleaseRecord) -> BTreeSet<usize> {
        let record_path = self.repository.changes().record_path().to_slash();
        let mut record_matches = BTreeSet::new();

        for (index, node) in self.repository.projects() {
            if node.language.version_scheme().source() != VersionSource::Manifest {
                record_matches.insert(index);

                continue;
            }

            let Some(version) = &node.package.version else {
                continue;
            };
            let id = &node.id;

            match record.versions.get(id) {
                Some(entry) if entry == version => {
                    record_matches.insert(index);
                }
                Some(entry) => self.report.errors.push(format!(
                    "{id} is {version}, but {record_path} records {entry}: {FIX}"
                )),
                None => self.report.errors.push(format!(
                    "{id} is {version}, but {record_path} doesn't record it: {FIX}"
                )),
            }
        }

        record_matches
    }

    /// The versions of `nodes` are those the change files consumed since `start` produce.
    fn check_versions_since(
        &mut self,
        git: &dyn Checkout,
        start: &str,
        start_record: Option<&ReleaseRecord>,
        nodes: &BTreeSet<usize>,
    ) -> Result<()> {
        let folder = self.repository.changes();
        let Some(release_changes) = self.resolve_changes(folder.released_files_since(git, start))
        else {
            return Ok(());
        };
        let comparison = Comparison {
            base: CommitId::short(start),
            changes: "the change files consumed since",
            fix: FIX.to_owned(),
        };

        if let Some(plan) = self.create_plan(&release_changes, start_record) {
            self.check_raised_versions(&comparison, &plan, start_record, nodes)?;
        }

        Ok(())
    }

    /// The changes of `nodes` since `start` are named by change files consumed since or pending.
    fn check_changes_since(
        &mut self,
        git: &dyn Checkout,
        start: &str,
        start_record: Option<&ReleaseRecord>,
        nodes: &BTreeSet<usize>,
        next_release: &[Change],
    ) -> Result<()> {
        let folder = self.repository.changes();
        let Some(release_changes) = self.resolve_changes(folder.released_files_since(git, start))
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

impl RecordCache<'_> {
    /// Follows the first-parent history of HEAD, on which a merge into the main branch is one commit, to the newest
    /// commit that changed the record entry of `id`; the working tree counts as the newest commit. A commit that adds
    /// the entry starts both. `None` when the working tree adds it.
    fn find_release_start(&mut self, id: &str, entry: &str) -> Result<Option<ReleaseStart>> {
        let mut commit = self.git.head()?;
        let start = |versions: &str, changes: &str| {
            Some(ReleaseStart {
                versions: versions.to_owned(),
                changes: changes.to_owned(),
            })
        };

        match self.read_entry(&commit, id)? {
            Some(head_entry) if head_entry == entry => {}
            Some(_) => return Ok(start(&commit, &commit)),
            None => return Ok(None),
        }

        loop {
            let Ok(parent) = self.git.resolve(&format!("{commit}~1")) else {
                return Ok(start(&commit, &commit));
            };
            let parent_entry = self.read_entry(&parent, id)?;

            if parent_entry.as_deref() != Some(entry) {
                return Ok(match parent_entry {
                    Some(_) => start(&parent, &commit),
                    None => start(&commit, &commit),
                });
            }

            commit = parent;
        }
    }

    fn read_entry(&mut self, commit: &str, id: &str) -> Result<Option<String>> {
        Ok(self
            .read(commit)?
            .and_then(|record| record.versions.get(id).cloned()))
    }

    fn read(&mut self, commit: &str) -> Result<Option<&ReleaseRecord>> {
        if !self.records.contains_key(commit) {
            let record = self
                .git
                .show(commit, &self.path)?
                .map(|text| {
                    ReleaseRecord::parse(
                        &text,
                        &format!("{} at {}", self.path.to_slash(), CommitId::short(commit)),
                    )
                })
                .transpose()?;

            self.records.insert(commit.to_owned(), record);
        }

        Ok(self.records[commit].as_ref())
    }
}
