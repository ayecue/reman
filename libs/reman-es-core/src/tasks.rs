use anyhow::{Context, Result};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Select {
    pub all: String,
    pub each: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageFilter {
    All,
    Library,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TaskTable {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suite: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// The package manager runs this script when `run` is `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub env: IndexMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub select: Option<Select>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packages: Option<PackageFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

impl TaskTable {
    pub fn merge(&self, other: &TaskTable) -> TaskTable {
        let mut env = self.env.clone();

        env.extend(other.env.clone());

        TaskTable {
            suite: other.suite.clone().or_else(|| self.suite.clone()),
            run: other.run.clone().or_else(|| self.run.clone()),
            script: other.script.clone().or_else(|| self.script.clone()),
            fix: other.fix.clone().or_else(|| self.fix.clone()),
            cwd: other.cwd.clone().or_else(|| self.cwd.clone()),
            env,
            select: other.select.clone().or_else(|| self.select.clone()),
            packages: other.packages.or(self.packages),
            after: other.after.clone().or_else(|| self.after.clone()),
            language: other.language.clone().or_else(|| self.language.clone()),
            enabled: other.enabled.or(self.enabled),
        }
    }
}

/// `reman.toml` overrides and extends these defaults.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultTaskTable {
    /// Substitution for `{packages}` across all packages or one package.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub select: Option<Select>,
    /// Command template for running `{script}` in `{packages}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Runs once per applicable workspace from the repository root.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub repository: IndexMap<String, TaskTable>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub workspace: IndexMap<String, TaskTable>,
}

impl DefaultTaskTable {
    pub const SCRIPT: &str = "{script}";

    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text).context("parsing task defaults")
    }

    pub fn render(&self) -> Result<String> {
        toml::to_string(self).context("writing task defaults")
    }

    /// Adds only tasks whose names are absent.
    pub fn extend(&mut self, other: DefaultTaskTable) {
        self.select = self.select.take().or(other.select);
        self.script = self.script.take().or(other.script);

        for (key, table) in other.repository {
            self.repository.entry(key).or_insert(table);
        }

        for (key, table) in other.workspace {
            self.workspace.entry(key).or_insert(table);
        }
    }
}
