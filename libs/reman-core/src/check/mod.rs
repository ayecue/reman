mod commit_tree;
mod pull_request;
mod release_readiness;
mod release_replay;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::Result;
use reman_es_core::{PathExt, Scope, VersionSource};

use crate::changes::{ChangeFile, Level, ReleaseHistory, ReleaseRecord};
use crate::checkout::CommitId;
use crate::config::VersionRaise;
use crate::diff::Diff;
use crate::release::plan::{Change, Plan, VersionGroupConflict};
use crate::repository::{Repository, Via};

const SAMPLE_FILES: usize = 3;
const SAMPLE_ORPHANS: usize = 5;

#[derive(Debug, Default)]
pub struct Report {
    pub errors: Vec<String>,
    pub notes: Vec<String>,
}

pub struct Check<'a> {
    repository: &'a Repository,
    report: Report,
}

#[derive(Clone, Copy)]
enum ChangeScope<'b> {
    Base(&'b str),
    LastRelease,
    NextRelease,
}

impl<'a> Check<'a> {
    pub fn run(repository: &'a Repository, base: Option<&str>) -> Result<Report> {
        let scope = match base.filter(|base| !base.is_empty()) {
            Some(base) => ChangeScope::Base(base),
            None => ChangeScope::LastRelease,
        };

        Self::run_scope(repository, scope)
    }

    pub fn run_before_prepare(repository: &'a Repository) -> Result<Report> {
        Self::run_scope(repository, ChangeScope::NextRelease)
    }

    fn run_scope(repository: &'a Repository, scope: ChangeScope<'_>) -> Result<Report> {
        let mut check = Check {
            repository,
            report: Report::default(),
        };

        check.check_problems();
        check.check_dependency_projects();
        check.check_versions();
        check.check_apps();
        check.check_dev_packages();
        check.check_development_workspaces();
        check.check_changelogs();
        check.check_changes(scope)?;

        Ok(check.report)
    }

    fn check_problems(&mut self) {
        for problem in &self.repository.problems {
            let messages = if problem.error {
                &mut self.report.errors
            } else {
                &mut self.report.notes
            };

            messages.push(problem.message.clone());
        }
    }

    fn check_dependency_projects(&mut self) {
        for edge in &self.repository.edges {
            let (from, to) = (
                &self.repository.nodes[edge.from],
                &self.repository.nodes[edge.to],
            );

            if edge.scope != Scope::Normal || !from.is_project() || to.is_project() {
                continue;
            }

            let via = match &edge.via {
                Via::Manifest => "its manifest".to_owned(),
                Via::Reference(file) => file.to_slash(),
                Via::Uses => "`uses`".to_owned(),
            };

            self.report.errors.push(format!(
                "{} ships {} ({via}), which has no [project]",
                from.id, to.id
            ));
        }
    }

    fn check_versions(&mut self) {
        for (_, node) in self.repository.projects() {
            match &node.package.version {
                None => self
                    .report
                    .errors
                    .push(format!("{} has no version in its manifest", node.id)),
                Some(version)
                    if node.language.version_source() == VersionSource::Manifest
                        && semver::Version::parse(version).is_err() =>
                {
                    self.report
                        .errors
                        .push(format!("{}: `{version}` is not a semver version", node.id));
                }
                Some(_) => {}
            }
        }
    }

    fn check_apps(&mut self) {
        let mut tags = BTreeMap::<String, Vec<&str>>::new();
        let mut latest = Vec::new();

        for (index, node) in self.repository.projects() {
            if node.is_release_target() {
                tags.entry(self.repository.tag(index, "{version}"))
                    .or_default()
                    .push(node.id.as_str());
            }

            if node.project.as_ref().is_some_and(|project| project.latest) {
                latest.push(node.id.as_str());
            }
        }

        for (tag, ids) in tags.iter().filter(|(_, ids)| ids.len() > 1) {
            self.report.errors.push(format!(
                "released apps {} share the tag {tag}",
                ids.join(" and ")
            ));
        }

        if latest.len() > 1 {
            self.report.errors.push(format!(
                "only one project can be `latest`: {}",
                latest.join(", ")
            ));
        }
    }

    fn check_dev_packages(&mut self) {
        let ids = self
            .repository
            .nodes
            .iter()
            .filter(|node| !node.is_project())
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>();

        if !ids.is_empty() {
            self.report.notes.push(format!(
                "{} package(s) without a [project], never released: {}",
                ids.len(),
                ids.join(", ")
            ));
        }
    }

    fn check_development_workspaces(&mut self) {
        for (_, node) in self.repository.projects() {
            let workspace = &self.repository.workspaces[node.workspace];

            if workspace.development {
                self.report.errors.push(format!(
                    "{} is a [project] in {}, a workspace for development only",
                    node.id,
                    workspace.path.describe_folder()
                ));
            }
        }
    }

    fn check_changelogs(&mut self) {
        for (_, node) in self.repository.projects() {
            let path = node.changelog();

            if !self.repository.root.join(&path).exists() {
                self.report.errors.push(format!(
                    "{} has no changelog {} (`reman init` writes one)",
                    node.id,
                    path.to_slash()
                ));
            }
        }
    }

    fn check_changes(&mut self, scope: ChangeScope<'_>) -> Result<()> {
        let folder = self.repository.changes();
        let Some(changes) = self.resolve_changes(folder.files(), false) else {
            return Ok(());
        };
        let base = match scope {
            ChangeScope::Base(base) => Some(base),
            ChangeScope::LastRelease | ChangeScope::NextRelease => None,
        };

        if self.repository.settings.versioning == VersionRaise::PullRequest {
            match scope {
                ChangeScope::Base(base) => return self.check_pull_request(base, changes),
                ChangeScope::LastRelease => return self.check_release_readiness(changes),
                ChangeScope::NextRelease => {}
            }
        }

        self.check_change_levels(&changes, folder.record()?.as_ref());
        self.check_version_groups(&changes, folder.record()?.as_ref());

        self.check_changes_since_releases(base, &changes)
    }

    /// Each project's changes count from its last release, or from `base` when that follows it, because the change
    /// files of a release cover the commits before it. A project the release record doesn't name, and a file of no
    /// package, count from the repository's last release.
    fn check_changes_since_releases(
        &mut self,
        base: Option<&str>,
        changes: &[Change],
    ) -> Result<()> {
        let git = self.repository.open_checkout()?;
        let mut history = ReleaseHistory::read(self.repository, &git)?;
        let starts = match self.repository.changes().record()? {
            Some(record) => history.find_release_starts(&record)?,
            None => BTreeMap::new(),
        };
        let last_release = match history.find_last_release(&starts)? {
            Some(last_release) => last_release,
            None => git.head()?,
        };
        let base = base.map(|base| git.resolve(base)).transpose()?;
        let follow_base = |release: &String| -> Result<String> {
            Ok(match &base {
                Some(base) if !git.is_ancestor(base, release)? => base.clone(),
                _ => release.clone(),
            })
        };
        let orphan_start = follow_base(&last_release)?;
        let mut nodes_by_release = BTreeMap::<&String, BTreeSet<usize>>::new();
        let mut nodes_by_start = BTreeMap::<String, BTreeSet<usize>>::new();

        for (index, _) in self.repository.projects() {
            let release = starts
                .get(&index)
                .map_or(&last_release, |start| &start.change_base);

            nodes_by_release.entry(release).or_default().insert(index);
        }

        nodes_by_start.entry(orphan_start.clone()).or_default();

        for (release, nodes) in nodes_by_release {
            nodes_by_start
                .entry(follow_base(release)?)
                .or_default()
                .extend(nodes);
        }

        for (start, nodes) in nodes_by_start {
            let mut diff = Diff::from_revision(self.repository, Some(&start))?;

            if start == orphan_start {
                self.check_orphans(&diff);
            }

            diff.release_files.retain(|node, _| nodes.contains(node));
            self.check_project_change_files(&diff, changes);
        }

        Ok(())
    }

    /// `is_historical` for change files that releases consumed, which may name packages removed since.
    fn resolve_changes(
        &mut self,
        files: Result<Vec<ChangeFile>>,
        is_historical: bool,
    ) -> Option<Vec<Change>> {
        let changes = files.and_then(|files| {
            files
                .iter()
                .map(|file| match is_historical {
                    true => Change::resolve_history(self.repository, file),
                    false => Change::resolve(self.repository, file),
                })
                .collect()
        });

        match changes {
            Ok(changes) => Some(changes),
            Err(error) => {
                self.report.errors.push(format!("{error:#}"));

                None
            }
        }
    }

    fn check_version_groups(&mut self, changes: &[Change], record: Option<&ReleaseRecord>) {
        if let Err(error) = Plan::new(self.repository, changes, record)
            && let Some(conflict) = error.downcast_ref::<VersionGroupConflict>()
        {
            self.report.errors.push(conflict.to_string());
        }
    }

    fn check_change_levels(&mut self, changes: &[Change], record: Option<&ReleaseRecord>) {
        let mut levels = BTreeMap::<usize, Level>::new();

        for (node, level) in changes.iter().flat_map(|change| &change.levels) {
            let change_level = levels.entry(*node).or_insert(Level::None);

            *change_level = (*change_level).max(*level);
        }

        for (index, node) in self.repository.projects() {
            if node.language.version_source() != VersionSource::History {
                continue;
            }

            let Some(current) = &node.package.version else {
                continue;
            };
            let previous = record
                .and_then(|record| record.versions.get(&node.id))
                .unwrap_or(current);
            let Some(movement) = Level::compare_versions(previous, current) else {
                continue;
            };
            let id = &node.id;
            let error = match levels.get(&index).copied() {
                Some(level) if level > Level::Patch && level != movement => {
                    format!(
                        "{id} is named `{level}`, but its version moved {previous} -> {current} ({movement})"
                    )
                }
                Some(level) if level <= Level::Patch && movement > Level::Patch => {
                    format!(
                        "{id} moved {previous} -> {current}, a {movement} change, but is named `{level}`"
                    )
                }
                None if movement > Level::Patch => {
                    format!("{id} moved {previous} -> {current} but no change file names it")
                }
                _ => continue,
            };

            self.report.errors.push(error);
        }
    }

    fn check_project_change_files(&mut self, diff: &Diff, changes: &[Change]) {
        let projects_in_changes = changes
            .iter()
            .flat_map(|change| change.levels.iter().map(|(node, _)| *node))
            .collect::<BTreeSet<_>>();

        for (node, files) in &diff.release_files {
            let id = &self.repository.nodes[*node].id;

            if !self.repository.nodes[*node].is_project() || projects_in_changes.contains(node) {
                continue;
            }

            self.report.errors.push(format!(
                "{id} changed since {} ({}) but no change file names it (`reman change {id}:<level>`, `none` if it needs no release)",
                CommitId::short(&diff.base),
                Self::describe_files(files),
            ));
        }
    }

    fn describe_files(files: &[PathBuf]) -> String {
        let sample = files
            .iter()
            .take(SAMPLE_FILES)
            .map(|file| file.to_slash())
            .collect::<Vec<_>>();
        let more = match files.len().checked_sub(SAMPLE_FILES) {
            Some(count) if count > 0 => format!(" and {count} more"),
            _ => String::new(),
        };

        format!("{}{more}", sample.join(", "))
    }

    fn check_orphans(&mut self, diff: &Diff) {
        if diff.orphans.is_empty() {
            return;
        }

        let sample = diff
            .orphans
            .iter()
            .take(SAMPLE_ORPHANS)
            .map(|file| file.to_slash())
            .collect::<Vec<_>>();

        self.report.notes.push(format!(
            "{} changed file(s) belong to no package: {}",
            diff.orphans.len(),
            sample.join(", ")
        ));
    }
}
