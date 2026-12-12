use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use indexmap::IndexMap;
use reman_es_core::PathExt;

use super::plan::Plan;
use crate::language::Language;
use crate::repository::Repository;

#[derive(Clone, Debug)]
pub struct HistoryLock {
    pub command: String,
}

impl HistoryLock {
    /// Groups one command per language and orders imported definitions first.
    pub fn find_all(repository: &Repository, plan: &Plan) -> Result<Vec<HistoryLock>> {
        let mut open = Vec::new();

        for release in &plan.releases {
            let node = &repository.nodes[release.node];

            if node
                .language
                .version_scheme()
                .has_open_version(&repository.root, &node.package)
                .with_context(|| format!("reading the history of {}", node.id))?
            {
                open.push(release.node);
            }
        }

        let imports = Self::read_imports(repository, &open)?;
        let mut groups = IndexMap::<Language, Vec<usize>>::new();

        for index in Self::order_imports_first(&open, &imports) {
            groups
                .entry(repository.nodes[index].language.clone())
                .or_default()
                .push(index);
        }

        let group_imports = groups
            .values()
            .enumerate()
            .map(|(group, indexes)| {
                let targets = groups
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
        let group_order =
            Self::order_imports_first(&(0..groups.len()).collect::<Vec<_>>(), &group_imports);
        let mut locks = Vec::new();
        let no_options = toml::Table::new();

        for group in group_order {
            let (language, indexes) = groups.get_index(group).context("a lock group")?;
            let folders = indexes
                .iter()
                .map(|index| Self::quote(&repository.nodes[*index].path().to_slash()))
                .collect::<Vec<_>>();
            let options = repository
                .languages
                .get(language)
                .map_or(&no_options, |table| &table.options);
            let command = language
                .version_scheme()
                .lock_command(options, &folders.join(" "))
                .map_err(|error| {
                    let node = &repository.nodes[indexes[0]];

                    anyhow!(
                        "{} {} is open; {error:#}",
                        node.id,
                        node.package.version.as_deref().unwrap_or_default()
                    )
                })?;

            locks.push(HistoryLock { command });
        }

        Ok(locks)
    }

    fn read_imports(
        repository: &Repository,
        indexes: &[usize],
    ) -> Result<BTreeMap<usize, Vec<usize>>> {
        let mut imports = BTreeMap::new();

        for &index in indexes {
            let node = &repository.nodes[index];
            let names = node
                .language
                .version_scheme()
                .read_imports(&repository.root, &node.package)
                .with_context(|| format!("reading the imports of {}", node.id))?;

            imports.insert(
                index,
                indexes
                    .iter()
                    .copied()
                    .filter(|other| names.contains(&repository.nodes[*other].name))
                    .collect::<Vec<_>>(),
            );
        }

        Ok(imports)
    }

    /// Locking an importer also locks its open imports, and `lock` fails on a folder without an open version.
    fn order_imports_first(items: &[usize], imports: &BTreeMap<usize, Vec<usize>>) -> Vec<usize> {
        let mut order = Vec::with_capacity(items.len());
        let mut remainder = items.to_vec();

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
        let output = Command::new("sh")
            .arg("-c")
            .arg(&self.command)
            .current_dir(root)
            .output()
            .with_context(|| format!("running `{}`; `sh` must be on PATH", self.command))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);

        if !output.status.success() {
            bail!(
                "`{}` failed ({}):\n{}{}",
                self.command,
                output.status,
                stdout,
                stderr
            );
        }

        print!("{stdout}");
        eprint!("{stderr}");

        Ok(())
    }

    fn quote(text: &str) -> String {
        let is_plain = !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-+:@%,".contains(c));

        if is_plain {
            text.to_owned()
        } else {
            format!("'{}'", text.replace('\'', r"'\''"))
        }
    }
}
