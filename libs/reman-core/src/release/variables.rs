use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use reman_es_core::PathExt;
use reman_vcs_core::Checkout;

/// Non-empty file variables override the process environment; empty file variables defer to it.
#[derive(Debug, Default)]
pub struct VariableTable {
    path: Option<PathBuf>,
    variables: BTreeMap<String, String>,
}

impl VariableTable {
    pub fn new(variables: BTreeMap<String, String>) -> Self {
        VariableTable {
            path: None,
            variables,
        }
    }

    /// Refuses a file the repository tracks, since it carries tokens.
    pub fn read(checkout: &dyn Checkout, root: &Path, path: &Path) -> Result<Self> {
        let absolute = std::env::current_dir()?.join(path).normalize();

        if let Ok(inside) = absolute.strip_prefix(root)
            && checkout.is_tracked(inside)?
        {
            bail!(
                "{} is tracked by git, but it carries tokens: `git rm --cached {}`, and name it in .gitignore",
                path.display(),
                inside.to_slash()
            );
        }

        let text = std::fs::read_to_string(&absolute)
            .with_context(|| format!("reading {}", path.display()))?;
        let variables = Self::parse(&text).with_context(|| path.display().to_string())?;

        Ok(VariableTable {
            path: Some(path.to_owned()),
            variables,
        })
    }

    /// `NAME=value` lines, optionally after `export` and with the value in quotes; `#` starts a comment line. Errors
    /// name the line, never its value.
    pub fn parse(text: &str) -> Result<BTreeMap<String, String>> {
        let mut variables = BTreeMap::new();

        for (index, line) in text.lines().enumerate() {
            let line = line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let line = line.strip_prefix("export ").unwrap_or(line);
            let (name, value) = line
                .split_once('=')
                .with_context(|| format!("line {} is not `NAME=value`", index + 1))?;
            let name = name.trim();
            let is_valid_name = name.bytes().enumerate().all(|(position, byte)| {
                byte == b'_'
                    || byte.is_ascii_alphabetic()
                    || (position > 0 && byte.is_ascii_digit())
            });

            if name.is_empty() || !is_valid_name {
                bail!("line {} names no variable", index + 1);
            }

            let value = value.trim();
            let value = ['"', '\'']
                .iter()
                .find_map(|quote| {
                    value
                        .strip_prefix(*quote)
                        .and_then(|value| value.strip_suffix(*quote))
                })
                .unwrap_or(value);

            variables.insert(name.to_owned(), value.to_owned());
        }

        Ok(variables)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn get(&self, name: &str) -> Option<String> {
        self.variables
            .get(name)
            .filter(|value| !value.is_empty())
            .cloned()
            .or_else(|| std::env::var(name).ok().filter(|value| !value.is_empty()))
    }

    pub fn file_variables(&self) -> impl Iterator<Item = (&str, &str)> {
        self.variables
            .iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(name, value)| (name.as_str(), value.as_str()))
    }
}
