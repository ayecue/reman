use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use reman_es_core::{PathExt, VersionSource};

use super::Check;
use super::pull_request::VersionComparison;
use crate::changes::{ReleaseHistory, ReleaseRecord};
use crate::checkout::{Checkout, CommitId};
use crate::diff::Diff;
use crate::release::plan::Change;

const FIX: &str = "run `reman release prepare` in a pull request";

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
        let mut history = ReleaseHistory::read(self.repository, &git)?;
        let mut version_bases = BTreeMap::<String, BTreeSet<usize>>::new();
        let mut change_bases = BTreeMap::<String, BTreeSet<usize>>::new();

        for (index, start) in history.find_release_starts(&record)? {
            if record_matches.contains(&index) {
                version_bases
                    .entry(start.version_base)
                    .or_default()
                    .insert(index);
                change_bases
                    .entry(start.change_base)
                    .or_default()
                    .insert(index);
            }
        }

        for (version_base, nodes) in version_bases {
            let version_record = history.read_record(&version_base)?.cloned();

            self.check_versions_since(&git, &version_base, version_record.as_ref(), &nodes)?;
        }

        for (change_base, nodes) in change_bases {
            let change_record = history.read_record(&change_base)?.cloned();

            self.check_changes_since(
                &git,
                &change_base,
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
            changes: "the change files consumed since",
            fix: FIX.to_owned(),
            record_origin: format!("{} records", CommitId::short(start)),
            record_name: format!("the release record of {}", CommitId::short(start)),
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
