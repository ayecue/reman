use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use indexmap::IndexMap;
use reman_es_core::{DefaultTaskTable, PathExt};

use super::{LINT, Mode, Selection, Step};
use crate::config::{PackageFilter, Select, TaskTable};
use crate::language::Language;
use crate::repository::Repository;

const PACKAGES: &str = "{packages}";
const NAME: &str = "{name}";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Owner {
    Repository,
    Workspace(usize),
    Project(usize),
}

#[derive(Clone, Debug)]
pub struct Instance {
    pub key: String,
    owner: Owner,
    pub table: TaskTable,
    folder: PathBuf,
    language: Option<Language>,
    select: Option<Select>,
}

impl Instance {
    pub fn find_all(repository: &Repository) -> Result<Vec<Instance>> {
        let mut instances = Vec::new();

        for (key, table) in Self::repository_tables(repository) {
            if table.script.is_some() && table.run.is_none() {
                bail!("{key}: `script` runs in the packages of a workspace; set `run`");
            }

            instances.push(Instance {
                key,
                owner: Owner::Repository,
                folder: PathBuf::new(),
                language: table
                    .language
                    .as_deref()
                    .map(|name| repository.reman.languages().find(name))
                    .transpose()?,
                select: table.select.clone(),
                table,
            });
        }

        for index in repository.workspace_order() {
            let workspace = &repository.workspaces[index];
            let file_tables = repository
                .languages
                .get(&workspace.language)
                .map(|language| language.tasks.clone())
                .unwrap_or_default();
            let mut tables = Self::overlay(&workspace.task_defaults.workspace, &file_tables);

            for (key, table) in &workspace.tasks {
                let task = tables
                    .get(key)
                    .map_or_else(|| table.clone(), |base: &TaskTable| base.merge(table));

                tables.insert(key.clone(), task);
            }

            for (key, mut table) in tables {
                let select = table
                    .select
                    .clone()
                    .or_else(|| repository.select(index).cloned());

                if let (None, Some(script)) = (&table.run, &table.script) {
                    table.run = Some(
                        Self::script_command(&workspace.task_defaults, script).with_context(
                            || format!("{}: {key}", workspace.path.describe_folder()),
                        )?,
                    );
                }

                instances.push(Instance {
                    key,
                    owner: Owner::Workspace(index),
                    table,
                    folder: workspace.path.clone(),
                    language: Some(workspace.language.clone()),
                    select,
                });
            }
        }

        for index in repository.node_order() {
            let node = &repository.nodes[index];

            for (key, table) in &node.tasks {
                if table.script.is_some() && table.run.is_none() {
                    bail!(
                        "{}: {key}: `script` runs in the packages of a workspace; set `run`",
                        node.id
                    );
                }

                instances.push(Instance {
                    key: key.clone(),
                    owner: Owner::Project(index),
                    table: table.clone(),
                    folder: node.path().to_path_buf(),
                    language: Some(node.language.clone()),
                    select: None,
                });
            }
        }

        Ok(instances)
    }

    fn repository_tables(repository: &Repository) -> IndexMap<String, TaskTable> {
        let mut defaults = IndexMap::new();

        for language in repository.reman.languages().all() {
            for workspace in repository
                .workspaces
                .iter()
                .filter(|workspace| workspace.language == *language)
            {
                for (key, table) in &workspace.task_defaults.repository {
                    defaults.entry(key.clone()).or_insert_with(|| TaskTable {
                        language: Some(language.name().to_owned()),
                        ..table.clone()
                    });
                }
            }
        }

        Self::overlay(&defaults, &repository.tasks)
    }

    /// Preserves configuration order and appends defaults without a configured table.
    fn overlay(
        defaults: &IndexMap<String, TaskTable>,
        file_tables: &IndexMap<String, TaskTable>,
    ) -> IndexMap<String, TaskTable> {
        let mut tables = file_tables
            .iter()
            .map(|(key, table)| {
                let table = defaults
                    .get(key)
                    .map_or_else(|| table.clone(), |base| base.merge(table));

                (key.clone(), table)
            })
            .collect::<IndexMap<_, _>>();

        for (key, table) in defaults {
            tables.entry(key.clone()).or_insert_with(|| table.clone());
        }

        tables
    }

    fn script_command(defaults: &DefaultTaskTable, script: &str) -> Result<String> {
        let command = defaults
            .script
            .as_deref()
            .context("`script` needs a package manager that runs package scripts")?;

        Ok(command.replace(DefaultTaskTable::SCRIPT, script))
    }

    pub fn command(&self, selection: &Selection<'_>) -> Option<String> {
        let is_outside_selection = self.table.enabled == Some(false)
            || (!selection.tasks.is_empty() && !selection.tasks.contains(&self.key))
            || (!selection.languages.is_empty()
                && !self
                    .language
                    .as_ref()
                    .is_some_and(|language| selection.languages.contains(language)));

        if is_outside_selection {
            return None;
        }

        let suite = self.table.suite.as_deref().unwrap_or_default();

        match selection.mode {
            Mode::Run
                if selection
                    .suites
                    .iter()
                    .any(|suite_name| suite_name == suite) =>
            {
                self.table.run.clone()
            }
            Mode::Fix if suite == LINT => self.table.fix.clone(),
            _ => None,
        }
    }

    pub fn step(
        &self,
        repository: &Repository,
        command: String,
        coverage: Option<&BTreeSet<usize>>,
    ) -> Result<Option<Step>> {
        let cwd = self
            .folder
            .join(self.table.cwd.as_deref().unwrap_or(""))
            .normalize();
        let covers = |path: &Path| path.starts_with(&cwd) || cwd.starts_with(path);
        let label = self.label(repository);
        let command = match (self.owner, coverage) {
            (_, None) => self.replace_packages(&label, command, None)?,
            (Owner::Repository, Some(coverage)) => {
                if !coverage
                    .iter()
                    .any(|node| covers(repository.nodes[*node].path()))
                {
                    return Ok(None);
                }

                command
            }
            (Owner::Workspace(index), Some(coverage)) => {
                let libraries_only = self.table.packages == Some(PackageFilter::Library);
                let names = coverage
                    .iter()
                    .map(|node| &repository.nodes[*node])
                    .filter(|node| node.workspace == index && covers(node.path()))
                    .filter(|node| !libraries_only || node.package.library)
                    .map(|node| node.name.as_str())
                    .collect::<Vec<_>>();

                if names.is_empty() {
                    return Ok(None);
                }

                self.replace_packages(&label, command, Some(&names))?
            }
            (Owner::Project(index), Some(coverage)) => {
                if !coverage.contains(&index) {
                    return Ok(None);
                }

                command
            }
        };

        Ok(Some(Step {
            label,
            command,
            cwd,
            env: self.table.env.clone(),
        }))
    }

    pub fn runs_after(&self, key: &str) -> bool {
        self.key != key
            && self
                .table
                .after
                .as_ref()
                .is_some_and(|after| after.iter().any(|other| other == key))
    }

    fn label(&self, repository: &Repository) -> String {
        match self.owner {
            Owner::Repository => self.key.clone(),
            Owner::Workspace(index) => {
                let path = &repository.workspaces[index].path;

                if path.as_os_str().is_empty() {
                    format!(".: {}", self.key)
                } else {
                    format!("{}: {}", path.to_slash(), self.key)
                }
            }
            Owner::Project(index) => format!("{}: {}", repository.nodes[index].id, self.key),
        }
    }

    fn replace_packages(
        &self,
        label: &str,
        command: String,
        names: Option<&[&str]>,
    ) -> Result<String> {
        if !command.contains(PACKAGES) {
            return Ok(command);
        }

        let select = self
            .select
            .as_ref()
            .with_context(|| format!("{label}: `{PACKAGES}` needs a `select`"))?;
        let packages = match names {
            None => select.all.clone(),
            Some(names) => names
                .iter()
                .map(|name| select.each.replace(NAME, name))
                .collect::<Vec<_>>()
                .join(" "),
        };

        Ok(command.replace(PACKAGES, &packages))
    }
}
