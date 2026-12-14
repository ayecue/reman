mod assets;
pub mod changelog;
pub mod lock;
pub mod plan;

mod package_files;
mod publish;
mod variables;

use anyhow::{Context, Result};
use changelog::Changelog;
use indexmap::IndexMap;
use jiff::civil::Date;
use lock::HistoryLockCommand;
use plan::{Plan, Release};
pub use publish::{Publication, PublishOptions, PublishSelection, Publisher};
use reman_es_core::{PathExt, VersionChange, VersionSource};
pub use variables::VariableSet;

use crate::changes::ReleaseRecord;
use crate::edits::FileEditSet;
use crate::repository::Repository;

pub struct Preparation {
    pub plan: Plan,
    pub edits: FileEditSet,
    pub lock_commands: Vec<HistoryLockCommand>,
}

impl Preparation {
    pub fn new(repository: &Repository, date: Date) -> Result<Self> {
        let mut preparation = Preparation {
            plan: Plan::from_change_files(repository)?,
            edits: FileEditSet::new(repository.tree()),
            lock_commands: Vec::new(),
        };

        if preparation.plan.is_empty() {
            return Ok(preparation);
        }

        preparation.lock_commands = HistoryLockCommand::find_all(repository, &preparation.plan)?;

        Self::write_versions(
            repository,
            &preparation.plan.releases,
            &mut preparation.edits,
        )?;

        for release in &preparation.plan.releases {
            Self::write_release(repository, release, date, &mut preparation.edits)?;
        }

        let release_folder = repository.changes().release_path(date);

        for change in &preparation.plan.change_files {
            let text = preparation
                .edits
                .read(change)?
                .with_context(|| format!("{} is missing", change.to_slash()))?;
            let name = change.file_name().context("a change file has a name")?;

            preparation.edits.write(&release_folder.join(name), text);
            preparation.edits.delete(change);
        }

        let record = preparation.record(repository, date);

        preparation
            .edits
            .write(&repository.changes().record_path(), record.render()?);

        Ok(preparation)
    }

    pub fn save(self, dry_run: bool) -> Result<()> {
        let root = self.edits.root().to_owned();

        self.edits.save(dry_run)?;

        for lock_command in &self.lock_commands {
            println!("$ {}", lock_command.command.format());

            if dry_run {
                println!("(dry run: not run)");
            } else {
                lock_command.run(&root)?;
            }
        }

        Ok(())
    }

    /// Batches changes per workspace for one ecosystem call and one package-manager call.
    pub(crate) fn write_versions(
        repository: &Repository,
        releases: &[Release],
        edits: &mut FileEditSet,
    ) -> Result<()> {
        let mut workspaces = IndexMap::<usize, Vec<&Release>>::new();

        for release in releases {
            let node = &repository.nodes[release.node];

            if node.language.version_source() == VersionSource::Manifest
                && release.version != release.previous
            {
                workspaces.entry(node.workspace).or_default().push(release);
            }
        }

        for (workspace, releases) in workspaces {
            let workspace = &repository.workspaces[workspace];
            let paths = repository.workspace_paths(&workspace.language);
            let mut changes = releases
                .iter()
                .map(|release| VersionChange {
                    package: &repository.nodes[release.node].package,
                    previous: &release.previous,
                    version: &release.version,
                    workspaces: &paths,
                })
                .collect::<Vec<_>>();
            let group_member_changes = repository
                .nodes
                .iter()
                .filter(|node| !node.is_project())
                .filter_map(|node| {
                    let group = node.package.version_group.as_ref()?;
                    let leader = changes
                        .iter()
                        .find(|change| change.package.version_group.as_ref() == Some(group))?;

                    Some(VersionChange {
                        package: &node.package,
                        previous: node.package.version.as_deref()?,
                        version: leader.version,
                        workspaces: &paths,
                    })
                })
                .collect::<Vec<_>>();

            changes.extend(group_member_changes);

            let ids = || {
                releases
                    .iter()
                    .map(|release| repository.nodes[release.node].id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };

            workspace
                .language
                .write_versions(&changes, edits)
                .with_context(|| format!("writing the versions of {}", ids()))?;

            if let Some(manager) = workspace.lock_manager() {
                manager
                    .write_lock_versions(&changes, edits)
                    .with_context(|| {
                        format!("writing the versions of {} into lock files", ids())
                    })?;
            }
        }

        Ok(())
    }

    fn write_release(
        repository: &Repository,
        release: &Release,
        date: Date,
        edits: &mut FileEditSet,
    ) -> Result<()> {
        let node = &repository.nodes[release.node];
        let path = node.changelog();
        let section = release.section(repository, date);
        let current = edits
            .read(&path)?
            .unwrap_or_else(|| Changelog::create_empty(&node.name));
        let text = Changelog::new(&current).insert_section(&section);

        edits.write(&path, text);

        Ok(())
    }

    fn record(&self, repository: &Repository, date: Date) -> ReleaseRecord {
        let mut record = ReleaseRecord {
            date,
            ..ReleaseRecord::default()
        };

        for (index, node) in repository.projects() {
            let version = self
                .plan
                .version_of(index)
                .map(str::to_owned)
                .or_else(|| node.package.version.clone());

            if let Some(version) = version {
                record.versions.insert(node.id.clone(), version);
            }
        }

        record
    }
}
