use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use reman_es_core::{PathExt, VersionSource};

use crate::changes::{ChangeFile, Level, ReleaseRecord};
use crate::repository::{Node, Repository};

#[derive(Clone, Debug)]
pub struct Change {
    pub path: PathBuf,
    pub levels: Vec<(usize, Level)>,
    pub note: String,
}

#[derive(Debug)]
pub struct Plan {
    pub releases: Vec<Release>,
    pub change_files: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct Release {
    pub node: usize,
    pub previous: String,
    pub version: String,
    pub level: Level,
    pub notes: Vec<Note>,
}

#[derive(Debug)]
pub struct VersionGroupConflict {
    pub group: String,
    pub versions: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VersionStart {
    Manifest,
    Record,
}

#[derive(Clone, Debug)]
pub struct Note {
    pub level: Level,
    pub through: Vec<usize>,
    pub text: String,
    pub change: PathBuf,
}

impl Change {
    /// A pending change file: every package it names exists.
    pub fn resolve(repository: &Repository, file: &ChangeFile) -> Result<Change> {
        Self::resolve_names(repository, file, false)
    }

    /// A change file an earlier release consumed, which is history: packages removed since are skipped.
    pub fn resolve_history(repository: &Repository, file: &ChangeFile) -> Result<Change> {
        Self::resolve_names(repository, file, true)
    }

    fn resolve_names(
        repository: &Repository,
        file: &ChangeFile,
        is_historical: bool,
    ) -> Result<Change> {
        let mut levels: Vec<(usize, Level)> = Vec::new();

        for (name, level) in &file.levels {
            let node = match repository
                .find_node(name)
                .with_context(|| file.path.to_slash())?
            {
                Some(node) => node,
                None if is_historical => continue,
                None => bail!("{}: no package is `{name}`", file.path.to_slash()),
            };

            if !repository.nodes[node].is_project() {
                bail!(
                    "{}: {} has no [project] (dev and test packages are never released)",
                    file.path.to_slash(),
                    repository.nodes[node].id
                );
            }

            match levels.iter_mut().find(|(other, _)| *other == node) {
                Some((_, current)) => *current = (*current).max(*level),
                None => levels.push((node, *level)),
            }
        }

        Ok(Change {
            path: file.path.clone(),
            levels,
            note: file.note.clone(),
        })
    }

    fn notes(&self, repository: &Repository) -> BTreeMap<usize, Note> {
        let levels = self.levels.iter().copied().collect::<BTreeMap<_, _>>();
        let mut reach: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();

        for (&node, _) in levels.iter().filter(|(_, level)| **level != Level::None) {
            for dependent in repository.collect_release_closure([node]) {
                reach.entry(dependent).or_default().insert(node);
            }
        }

        reach
            .into_iter()
            .filter(|(node, _)| repository.nodes[*node].is_project())
            .map(|(node, through)| {
                let note = match levels
                    .get(&node)
                    .copied()
                    .filter(|level| *level > Level::None)
                {
                    Some(level) => self.note(level, Vec::new()),
                    None => self.note(
                        Level::Patch,
                        through.into_iter().filter(|other| *other != node).collect(),
                    ),
                };

                (node, note)
            })
            .collect()
    }

    fn note(&self, level: Level, through: Vec<usize>) -> Note {
        Note {
            level,
            through,
            text: self.note.clone(),
            change: self.path.clone(),
        }
    }
}

impl Plan {
    pub fn from_change_files(repository: &Repository) -> Result<Plan> {
        let folder = repository.changes();
        let changes = folder
            .files()?
            .iter()
            .map(|file| Change::resolve(repository, file))
            .collect::<Result<Vec<_>>>()?;

        Plan::new(repository, &changes, folder.record()?.as_ref())
    }

    pub fn new(
        repository: &Repository,
        changes: &[Change],
        record: Option<&ReleaseRecord>,
    ) -> Result<Plan> {
        Self::build(repository, changes, record, VersionStart::Manifest)
    }

    pub fn from_record(
        repository: &Repository,
        changes: &[Change],
        record: Option<&ReleaseRecord>,
    ) -> Result<Plan> {
        Self::build(repository, changes, record, VersionStart::Record)
    }

    fn build(
        repository: &Repository,
        changes: &[Change],
        record: Option<&ReleaseRecord>,
        start: VersionStart,
    ) -> Result<Plan> {
        Self::check_group_versions(repository)?;

        let mut notes: BTreeMap<usize, Vec<Note>> = BTreeMap::new();

        for change in changes {
            for (node, note) in change.notes(repository) {
                notes.entry(node).or_default().push(note);
            }
        }

        let mut releases = Vec::new();

        for node in repository.node_order() {
            if let Some(notes) = notes.remove(&node) {
                releases.push(Release::new(repository, node, notes, record, start)?);
            }
        }

        Self::raise_version_groups(repository, &mut releases);

        let plan = Plan {
            releases,
            change_files: changes.iter().map(|change| change.path.clone()).collect(),
        };

        if let Some(conflict) = plan
            .find_version_group_conflicts(repository)
            .into_iter()
            .next()
        {
            return Err(conflict.into());
        }

        Ok(plan)
    }

    /// The projects of a group start at one version, before anything is written.
    fn check_group_versions(repository: &Repository) -> Result<()> {
        let mut groups = BTreeMap::<&str, Vec<&Node>>::new();

        for (_, node) in repository.projects() {
            if let Some(group) = &node.version_group {
                groups.entry(group).or_default().push(node);
            }
        }

        for (group, nodes) in groups {
            if nodes
                .iter()
                .any(|node| node.package.version != nodes[0].package.version)
            {
                bail!(
                    "the version group {group} has projects at different versions ({}): give them one version first",
                    nodes
                        .iter()
                        .map(|node| format!(
                            "{} {}",
                            node.id,
                            node.package
                                .version
                                .as_deref()
                                .unwrap_or("without a version")
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }

        Ok(())
    }

    fn raise_version_groups(repository: &Repository, releases: &mut [Release]) {
        let mut levels = BTreeMap::<&str, Level>::new();
        let group_of = |release: &Release| {
            let node = &repository.nodes[release.node];

            (node.language.version_source() == VersionSource::Manifest)
                .then_some(node.version_group.as_deref())
                .flatten()
        };

        for release in releases.iter() {
            if let Some(group) = group_of(release) {
                let level = levels.entry(group).or_insert(Level::None);

                *level = (*level).max(release.level);
            }
        }

        for release in releases.iter_mut() {
            let Some(level) = group_of(release).map(|group| levels[group]) else {
                continue;
            };

            if release.level < level
                && let Ok(previous) = semver::Version::parse(&release.previous)
            {
                release.level = level;
                release.version = level.bump(&previous).to_string();
            }
        }
    }

    pub fn find_version_group_conflicts(
        &self,
        repository: &Repository,
    ) -> Vec<VersionGroupConflict> {
        let mut groups = BTreeMap::<&str, Vec<usize>>::new();

        for (index, node) in repository.projects() {
            if let Some(group) = &node.version_group {
                groups.entry(group).or_default().push(index);
            }
        }

        groups
            .into_iter()
            .filter_map(|(group, nodes)| {
                let releases = nodes
                    .iter()
                    .map(|node| self.releases.iter().find(|release| release.node == *node))
                    .collect::<Vec<_>>();
                let versions = nodes
                    .iter()
                    .zip(&releases)
                    .map(|(node, release)| {
                        let version = match release {
                            Some(release) if release.version != release.previous => {
                                release.version.clone()
                            }
                            _ => format!(
                                "{} (unchanged)",
                                repository.nodes[*node]
                                    .package
                                    .version
                                    .as_deref()
                                    .unwrap_or("")
                            ),
                        };

                        (repository.nodes[*node].id.clone(), version)
                    })
                    .collect::<Vec<_>>();
                let has_uniform_version = versions
                    .iter()
                    .all(|(_, version)| *version == versions[0].1);

                (!has_uniform_version).then(|| VersionGroupConflict {
                    group: group.to_owned(),
                    versions,
                })
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.releases.is_empty() && self.change_files.is_empty()
    }

    pub fn version_of(&self, node: usize) -> Option<&str> {
        self.releases
            .iter()
            .find(|release| release.node == node)
            .map(|release| release.version.as_str())
    }

    pub fn describe(&self, repository: &Repository) -> String {
        let mut text = String::new();

        if self.releases.is_empty() {
            text.push_str("Nothing to release.\n");
        }

        for release in &self.releases {
            let node = &repository.nodes[release.node];
            let reasons = release
                .notes
                .iter()
                .map(|note| note.reason(repository))
                .collect::<Vec<_>>();

            let _ = writeln!(
                text,
                "{} {} -> {} ({}{})\n    {}",
                node.id,
                release.previous,
                release.version,
                release.level,
                if node.is_release_target() {
                    ", tagged"
                } else {
                    ""
                },
                reasons.join("\n    ")
            );
        }

        if !self.change_files.is_empty() {
            let _ = writeln!(text, "Consumes {} change file(s).", self.change_files.len());
        }

        text
    }
}

impl Release {
    fn new(
        repository: &Repository,
        node: usize,
        notes: Vec<Note>,
        record: Option<&ReleaseRecord>,
        start: VersionStart,
    ) -> Result<Self> {
        let package = &repository.nodes[node];
        let level = notes
            .iter()
            .map(|note| note.level)
            .max()
            .unwrap_or(Level::None);
        let record_version = record.and_then(|record| record.versions.get(&package.id));
        let current = package
            .package
            .version
            .clone()
            .with_context(|| format!("{} has no version", package.id))?;
        let (previous, version) = match package.language.version_source() {
            VersionSource::Manifest => {
                // A project the record lacks starts at its group's recorded version, else at its current version,
                // which its first release retains.
                let group_version = || {
                    let group = package.version_group.as_ref()?;

                    repository
                        .nodes
                        .iter()
                        .filter(|other| other.version_group.as_ref() == Some(group))
                        .find_map(|other| record?.versions.get(&other.id))
                };
                let previous = match (start, record_version.or_else(group_version)) {
                    (VersionStart::Record, Some(version)) => version.clone(),
                    (VersionStart::Record, None) => {
                        return Ok(Release {
                            node,
                            previous: current.clone(),
                            version: current,
                            level,
                            notes,
                        });
                    }
                    (VersionStart::Manifest, _) => current,
                };
                let semver_version = semver::Version::parse(&previous).with_context(|| {
                    format!("{}: `{previous}` is not a semver version", package.id)
                })?;
                let version = level.bump(&semver_version).to_string();

                (previous, version)
            }
            VersionSource::History => (
                record_version.cloned().unwrap_or_else(|| current.clone()),
                current,
            ),
        };

        Ok(Release {
            node,
            previous,
            version,
            level,
            notes,
        })
    }
}

impl Note {
    fn reason(&self, repository: &Repository) -> String {
        match self.through.as_slice() {
            [] => format!("{} ({})", self.change.to_slash(), self.level),
            through => {
                let names = through
                    .iter()
                    .map(|node| repository.display_name(*node))
                    .collect::<Vec<_>>();

                format!("{} through {}", self.change.to_slash(), names.join(", "))
            }
        }
    }
}

impl std::fmt::Display for VersionGroupConflict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let versions = self
            .versions
            .iter()
            .map(|(id, version)| format!("{id} {version}"))
            .collect::<Vec<_>>();

        write!(
            formatter,
            "{} share {}, which releases them at one version, but the plan gives them different versions: {}",
            self.versions
                .iter()
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            self.group,
            versions.join(", "),
        )
    }
}

impl std::error::Error for VersionGroupConflict {}
