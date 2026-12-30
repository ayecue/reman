use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::{Context, Result};
use reman_es_core::{PathExt, VersionSource};

use super::Check;
use super::commit_tree::CommitTree;
use crate::changes::{Level, ReleaseRecord};
use crate::checkout::{Checkout, CommitId};
use crate::diff::Diff;
use crate::edits::FileEditSet;
use crate::release::Preparation;
use crate::release::changelog::Changelog;
use crate::release::plan::{Change, Plan, Release, VersionGroupConflict};

pub(super) struct VersionComparison<'b> {
    pub changes: &'b str,
    pub fix: String,
    /// Followed by a project's version there, such as "main records".
    pub record_origin: String,
    pub record_name: String,
}

impl Check<'_> {
    pub(super) fn check_pull_request(
        &mut self,
        base: &str,
        next_release: Vec<Change>,
    ) -> Result<()> {
        let git = self.repository.open_checkout()?;
        let base_commit = git.resolve(base)?;

        if !git.is_ancestor(&base_commit, &git.head()?)? {
            self.report.errors.push(format!(
                "the branch is not up to date with {base}: its head {} is not in the branch's history; rebase the branch onto {base} or merge {base} into it",
                CommitId::short(&base_commit)
            ));
            self.report.notes.push(format!(
                "the versions and change files are checked once the branch contains {base}"
            ));

            return Ok(());
        }

        let folder = self.repository.changes();
        let record_path = folder.record_path();
        let record_text = git.read_file(&base_commit, &record_path)?;
        let comparison = VersionComparison {
            changes: "the branch's changes",
            fix: format!("run `reman release prepare` on top of {base}"),
            record_origin: match record_text {
                Some(_) => format!("{base} records"),
                None => format!("the manifests of {base}, which has no release record, give"),
            },
            record_name: match record_text {
                Some(_) => format!("the release record of {base}"),
                None => format!("the manifests of {base}"),
            },
        };
        let base_record = match record_text {
            Some(text) => {
                ReleaseRecord::parse(&text, &format!("{} at {base}", record_path.to_slash()))?
            }
            None => CommitTree::write(self.repository, &git, &base_commit)
                .and_then(|tree| tree.read_record(self.repository))
                .with_context(|| {
                    format!(
                        "reading the versions of {base}, which has no {}",
                        record_path.to_slash()
                    )
                })?,
        };
        let base_record = Some(base_record);
        let Some(mut changes) =
            self.resolve_changes(folder.release_files_since(&git, &base_commit), true)
        else {
            return Ok(());
        };

        self.check_next_release_changes(&next_release);
        changes.extend(next_release);
        self.check_change_levels(&changes, base_record.as_ref());

        let projects = self
            .repository
            .projects()
            .map(|(index, _)| index)
            .collect::<BTreeSet<_>>();

        if let Some(plan) = self.create_plan(&changes, base_record.as_ref()) {
            self.check_version_raises(&comparison, &plan, base_record.as_ref(), &projects)?;
        }

        let raises = self.find_raises(base_record.as_ref());
        let raise_files = self.find_raise_files(&git, &base_commit, &raises);
        let mut diff = Diff::from_revision(self.repository, Some(&base_commit))?;

        for files in diff.release_files.values_mut() {
            files.retain(|file| !raise_files.contains(file));
        }

        diff.release_files.retain(|_, files| !files.is_empty());
        diff.orphans.retain(|file| !raise_files.contains(file));

        self.check_project_change_files(&diff, &changes);
        self.check_orphans(&diff);

        Ok(())
    }

    pub(super) fn check_next_release_changes(&mut self, next_release: &[Change]) {
        for change in next_release {
            if change.levels.iter().any(|(_, level)| *level != Level::None) {
                self.report.errors.push(format!(
                    "{} is pending, but it raises versions: run `reman release prepare` in a pull request",
                    change.path.to_slash()
                ));
            }
        }
    }

    pub(super) fn create_plan(
        &mut self,
        changes: &[Change],
        base_record: Option<&ReleaseRecord>,
    ) -> Option<Plan> {
        match Plan::from_record(self.repository, changes, base_record) {
            Ok(plan) => Some(plan),
            Err(error) => {
                self.report
                    .errors
                    .push(match error.downcast_ref::<VersionGroupConflict>() {
                        Some(conflict) => conflict.to_string(),
                        None => format!("{error:#}"),
                    });

                None
            }
        }
    }

    pub(super) fn check_version_raises(
        &mut self,
        comparison: &VersionComparison<'_>,
        plan: &Plan,
        base_record: Option<&ReleaseRecord>,
        nodes: &BTreeSet<usize>,
    ) -> Result<()> {
        let record = self.repository.changes().record()?;
        let VersionComparison {
            changes,
            fix,
            record_origin,
            record_name,
        } = comparison;

        for (index, node) in self.repository.projects() {
            if !nodes.contains(&index) || node.language.version_source() != VersionSource::Manifest
            {
                continue;
            }

            let Some(version) = &node.package.version else {
                continue;
            };
            let id = &node.id;
            let Some(start) = base_record.and_then(|record| record.versions.get(id)) else {
                self.report.notes.push(format!(
                    "{id} is not in {record_name}, so its version {version} is not checked"
                ));

                continue;
            };
            let release = plan
                .releases
                .iter()
                .find(|release| release.node == index && release.version != *start);
            let plan_version = release.map_or(start, |release| &release.version);

            if version != plan_version {
                let reason = match release {
                    Some(release) => format!("{changes} raise it `{}`", release.level),
                    None => format!("none of {changes} raises it"),
                };

                self.report.errors.push(format!(
                    "{id} is {version}, expected {plan_version}: {record_origin} {start} and {reason}; {fix}"
                ));
            } else if release.is_some() {
                self.check_release_files(node.changelog(), id, version, record.as_ref());
            }
        }

        Ok(())
    }

    pub(super) fn find_unexpected_versions(
        &self,
        plan: &Plan,
        base_record: Option<&ReleaseRecord>,
        nodes: &BTreeSet<usize>,
    ) -> BTreeSet<usize> {
        nodes
            .iter()
            .copied()
            .filter(|index| {
                let node = &self.repository.nodes[*index];
                let start = base_record.and_then(|record| record.versions.get(&node.id));

                node.language.version_source() == VersionSource::Manifest
                    && start.is_some_and(|start| {
                        node.package.version.as_deref()
                            != Some(plan.version_of(*index).unwrap_or(start))
                    })
            })
            .collect()
    }

    /// The reversed versions let `Preparation::write_versions` restore the base record.
    pub(super) fn find_raises(&self, base_record: Option<&ReleaseRecord>) -> Vec<Release> {
        self.repository
            .projects()
            .filter(|(_, node)| node.language.version_source() == VersionSource::Manifest)
            .filter_map(|(index, node)| {
                let version = node.package.version.as_ref()?;
                let start = base_record?.versions.get(&node.id)?;

                (version != start).then(|| Release {
                    node: index,
                    previous: version.clone(),
                    version: start.clone(),
                    level: Level::None,
                    notes: Vec::new(),
                    dependencies: Vec::new(),
                })
            })
            .collect()
    }

    pub(super) fn check_release_files(
        &mut self,
        changelog: PathBuf,
        id: &str,
        version: &str,
        record: Option<&ReleaseRecord>,
    ) {
        let record_path = self.repository.changes().record_path();
        let record_version = record.and_then(|record| record.versions.get(id));

        if record_version.map(String::as_str) != Some(version) {
            self.report.errors.push(format!(
                "{} records {id} at {}, not {version}: run `reman release prepare`",
                record_path.to_slash(),
                record_version.map_or("no version", String::as_str)
            ));
        }

        let text =
            std::fs::read_to_string(self.repository.root.join(&changelog)).unwrap_or_default();

        if Changelog::new(&text).notes_of(version).is_none() {
            self.report.errors.push(format!(
                "{} has no section for {id} {version}: run `reman release prepare`",
                changelog.to_slash()
            ));
        }
    }

    pub(super) fn find_raise_files(
        &mut self,
        git: &Checkout,
        base: &str,
        raises: &[Release],
    ) -> BTreeSet<PathBuf> {
        let mut edits = FileEditSet::new(self.repository.tree());

        if let Err(error) = Preparation::write_versions(self.repository, raises, &mut edits) {
            self.report.notes.push(format!(
                "writing the recorded versions back failed, so the files of the version raise count as changes: {error:#}"
            ));

            return BTreeSet::new();
        }

        let writes = edits.writes();
        let paths = writes
            .iter()
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>();
        let base_texts = match git.read_files(base, &paths) {
            Ok(base_texts) => base_texts,
            Err(error) => {
                self.report.notes.push(format!(
                    "reading the files of the version raise at the base failed, so they count as changes: {error:#}"
                ));

                return BTreeSet::new();
            }
        };

        writes
            .into_iter()
            .zip(base_texts)
            .filter(|((_, text), before)| before.as_ref() == Some(text))
            .map(|((path, _), _)| path)
            .collect()
    }
}
