//! In pull-request versioning a pull request raises the versions itself, so its check recomputes the raise from the
//! release record of the base and the change files of the pull request, and compares it with the branch.

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::Result;
use reman_es_core::{PathExt, VersionSource};
use reman_vcs_core::{Checkout, CommitId};

use super::Check;
use crate::changes::{Level, ReleaseRecord};
use crate::diff::Diff;
use crate::edits::EditTable;
use crate::release::Preparation;
use crate::release::changelog::Changelog;
use crate::release::plan::{Change, Plan, Release, VersionGroupConflict};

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
        let base_record = git
            .show(&base_commit, &record_path)?
            .map(|text| {
                ReleaseRecord::parse(&text, &format!("{} at {base}", record_path.to_slash()))
            })
            .transpose()?;
        let Some(mut changes) =
            self.resolve_changes(folder.released_files_since(&*git, &base_commit))
        else {
            return Ok(());
        };

        self.check_next_release_changes(&next_release);
        changes.extend(next_release);
        self.check_declared_versions(&changes, base_record.as_ref());

        let raises = match Plan::from_record(self.repository, &changes, base_record.as_ref()) {
            Ok(plan) => self.check_raised_versions(base, &plan, base_record.as_ref())?,
            Err(error) => {
                self.report
                    .errors
                    .push(match error.downcast_ref::<VersionGroupConflict>() {
                        Some(conflict) => conflict.to_string(),
                        None => format!("{error:#}"),
                    });

                Vec::new()
            }
        };
        let raise_files = self.find_raise_files(&*git, &base_commit, &raises);
        let mut diff = Diff::from_revision(self.repository, Some(&base_commit))?;

        for files in diff.release_files.values_mut() {
            files.retain(|file| !raise_files.contains(file));
        }

        diff.release_files.retain(|_, files| !files.is_empty());
        diff.orphans.retain(|file| !raise_files.contains(file));

        self.check_unnamed_projects(&diff, &changes);
        self.check_orphans(&diff);

        Ok(())
    }

    fn check_next_release_changes(&mut self, next_release: &[Change]) {
        for change in next_release {
            if change.levels.iter().any(|(_, level)| *level != Level::None) {
                self.report.errors.push(format!(
                    "{} is pending, but a pull request raises the versions of its changes: run `reman release prepare`",
                    change.path.to_slash()
                ));
            }
        }
    }

    /// Compares each project with the version the plan gives it. Returns the raises the branch made, from its version
    /// back to the recorded one.
    fn check_raised_versions(
        &mut self,
        base: &str,
        plan: &Plan,
        base_record: Option<&ReleaseRecord>,
    ) -> Result<Vec<Release>> {
        let record = self.repository.changes().record()?;
        let mut raises = Vec::new();

        for (index, node) in self.repository.projects() {
            if node.language.version_scheme().source() != VersionSource::Manifest {
                continue;
            }

            let Some(version) = &node.package.version else {
                continue;
            };
            let id = &node.id;
            let Some(start) = base_record.and_then(|record| record.versions.get(id)) else {
                self.report.notes.push(format!(
                    "{id} is not in the release record of {base}, so its version {version} is not checked"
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
                    Some(release) => format!("the branch's changes raise it `{}`", release.level),
                    None => "no change of the branch raises it".to_owned(),
                };

                self.report.errors.push(format!(
                    "{id} is {version}, expected {plan_version}: {base} records {start} and {reason}; run `reman release prepare` on top of {base}"
                ));
            } else if release.is_some() {
                self.check_release_files(node.changelog(), id, version, record.as_ref());
            }

            if version != start {
                raises.push(Release {
                    node: index,
                    previous: version.clone(),
                    version: start.clone(),
                    level: Level::None,
                    notes: Vec::new(),
                });
            }
        }

        Ok(raises)
    }

    fn check_release_files(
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

    /// Files whose only difference from the base is the version raise, found by writing the recorded versions back.
    fn find_raise_files(
        &mut self,
        git: &dyn Checkout,
        base: &str,
        raises: &[Release],
    ) -> BTreeSet<PathBuf> {
        let mut edits = EditTable::new(self.repository.tree());

        if let Err(error) = Preparation::write_versions(self.repository, raises, &mut edits) {
            self.report.notes.push(format!(
                "writing the recorded versions back failed, so the files of the version raise count as changes: {error:#}"
            ));

            return BTreeSet::new();
        }

        edits
            .writes()
            .into_iter()
            .filter(|(path, text)| {
                git.show(base, path)
                    .ok()
                    .flatten()
                    .is_some_and(|before| before == *text)
            })
            .map(|(path, _)| path)
            .collect()
    }
}
