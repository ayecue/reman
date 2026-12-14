use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use indexmap::IndexMap;
use reman_es_core::{Argument, Command};
use reman_worker_manager::ExitDescription;

use super::plan::Plan;
use crate::language::{Language, VersionState};
use crate::repository::Repository;

#[derive(Clone, Debug)]
pub struct HistoryLockCommand {
    pub command: Command,
}

impl HistoryLockCommand {
    /// Groups one command per language and orders import_targets definitions first.
    pub fn find_all(repository: &Repository, plan: &Plan) -> Result<Vec<HistoryLockCommand>> {
        let states = Self::read_version_states(repository, plan)?;
        let open = plan
            .releases
            .iter()
            .map(|release| release.node)
            .filter(|node| states[node].open)
            .collect::<Vec<_>>();
        let imports = open
            .iter()
            .map(|&index| {
                let names = &states[&index].imports;
                let import_targets = open
                    .iter()
                    .copied()
                    .filter(|other| names.contains(&repository.nodes[*other].name))
                    .collect::<Vec<_>>();

                (index, import_targets)
            })
            .collect::<BTreeMap<_, _>>();
        let mut language_nodes = IndexMap::<Language, Vec<usize>>::new();

        for index in Self::order_imports_first(&open, &imports) {
            language_nodes
                .entry(repository.nodes[index].language.clone())
                .or_default()
                .push(index);
        }

        let group_imports = language_nodes
            .values()
            .enumerate()
            .map(|(group, indexes)| {
                let targets = language_nodes
                    .values()
                    .enumerate()
                    .filter(|(other, others)| {
                        *other != group
                            && indexes.iter().any(|index| {
                                imports[index].iter().any(|import| others.contains(import))
                            })
                    })
                    .map(|(other, _)| other)
                    .collect();

                (group, targets)
            })
            .collect::<BTreeMap<_, _>>();
        let group_order = Self::order_imports_first(
            &(0..language_nodes.len()).collect::<Vec<_>>(),
            &group_imports,
        );
        let mut commands = Vec::new();
        let no_options = toml::Table::new();

        for group in group_order {
            let (language, indexes) = language_nodes.get_index(group).context("a lock group")?;
            let folders = indexes
                .iter()
                .map(|index| repository.nodes[*index].path().to_path_buf())
                .collect::<Vec<_>>();
            let options = repository
                .languages
                .get(language)
                .map_or(&no_options, |table| &table.options);
            let command = language.lock_command(options, &folders).map_err(|error| {
                let node = &repository.nodes[indexes[0]];

                anyhow!(
                    "{} {} is open; {error:#}",
                    node.id,
                    node.package.version.as_deref().unwrap_or_default()
                )
            })?;

            commands.push(HistoryLockCommand { command });
        }

        Ok(commands)
    }

    /// The version state of each released package, in one call per language.
    fn read_version_states(
        repository: &Repository,
        plan: &Plan,
    ) -> Result<BTreeMap<usize, VersionState>> {
        let mut language_releases = IndexMap::<Language, Vec<usize>>::new();

        for release in &plan.releases {
            language_releases
                .entry(repository.nodes[release.node].language.clone())
                .or_default()
                .push(release.node);
        }

        let mut states = BTreeMap::new();

        for (language, indexes) in language_releases {
            let packages = indexes
                .iter()
                .map(|index| &repository.nodes[*index].package)
                .collect::<Vec<_>>();
            let language_states = language
                .read_version_states(&packages)
                .with_context(|| format!("reading the history of the {language} packages"))?;

            if language_states.len() != indexes.len() {
                bail!(
                    "the worker of {language} returned {} version states for {} packages",
                    language_states.len(),
                    indexes.len()
                );
            }

            states.extend(indexes.into_iter().zip(language_states));
        }

        Ok(states)
    }

    /// Locking an importer also locks its open imports, and `lock` fails on a folder without an open version.
    fn order_imports_first(
        vertices: &[usize],
        imports: &BTreeMap<usize, Vec<usize>>,
    ) -> Vec<usize> {
        let mut order = Vec::with_capacity(vertices.len());
        let mut remainder = vertices.to_vec();

        while !remainder.is_empty() {
            let ready = remainder
                .iter()
                .position(|item| imports[item].iter().all(|import| order.contains(import)))
                .unwrap_or(0);

            order.push(remainder.remove(ready));
        }

        order
    }

    pub fn run(&self, root: &Path) -> Result<()> {
        let command = &self.command;
        let arguments = command
            .arguments
            .iter()
            .map(|argument| match argument {
                Argument::Text(text) => Ok(text.as_str()),
                Argument::Variable(name) => bail!(
                    "`{}` reads {name}, which a lock command can't",
                    command.format()
                ),
            })
            .collect::<Result<Vec<_>>>()?;
        let output = std::process::Command::new(&command.program)
            .args(arguments)
            .envs(command.environment.iter().cloned())
            .current_dir(root.join(&command.folder))
            .output()
            .with_context(|| format!("running `{}`", command.format()))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        if !output.status.success() {
            bail!(
                "`{}` failed ({}):\n{}{}",
                command.format(),
                ExitDescription::from_status(output.status),
                stdout,
                stderr
            );
        }

        print!("{stdout}");
        eprint!("{stderr}");

        Ok(())
    }
}
