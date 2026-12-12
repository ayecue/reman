mod settings;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use indexmap::IndexMap;
use reman_es_core::{FileTree, PathExt};
pub use reman_es_core::{PackageFilter, Select, TaskTable};
use serde::{Deserialize, Serialize};
pub use settings::{ProjectBase, ProjectSettings, Setting};
use strum::{Display, EnumString, VariantNames};

pub const FILE_NAME: &str = "reman.toml";

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositoryTable>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceTable>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectTable>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub languages: IndexMap<String, LanguageTable>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub tasks: IndexMap<String, TaskTable>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub plugins: IndexMap<String, PluginTable>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct PluginTable {
    /// Relative to the repository root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Runs before the worker starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ecosystems: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub package_managers: Vec<String>,
}

pub enum PluginProgram<'a> {
    Local {
        path: &'a str,
        build: Option<&'a str>,
    },
    Release {
        source: &'a str,
    },
}

impl PluginTable {
    pub fn program(&self) -> Result<PluginProgram<'_>> {
        match (&self.path, &self.source) {
            (Some(path), None) => Ok(PluginProgram::Local {
                path,
                build: self.build.as_deref(),
            }),
            (None, Some(source)) if self.build.is_none() => Ok(PluginProgram::Release { source }),
            (None, Some(_)) => bail!("`build` builds a `path` program, not a `source`"),
            (Some(_), Some(_)) => bail!("`path` and `source` exclude each other"),
            (None, None) => bail!("names no program: `path` or `source`"),
        }
    }
}

/// `hosts` accepts linked host keys such as `github = "owner/name"`.
#[derive(Debug, Deserialize, Serialize)]
pub struct RepositoryTable {
    #[serde(flatten)]
    pub hosts: toml::Table,
    #[serde(default = "RepositoryTable::default_tag")]
    pub tag: String,
    #[serde(default = "RepositoryTable::default_changes")]
    pub changes: String,
    #[serde(default, skip_serializing_if = "VersionRaise::is_default")]
    pub versioning: VersionRaise,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectDefaultTable>,
}

/// When versions are raised: by `release prepare` on the release branch, or by each pull request.
#[derive(Clone, Copy, Debug, Default, Deserialize, Display, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum VersionRaise {
    #[default]
    Release,
    PullRequest,
}

impl VersionRaise {
    fn is_default(&self) -> bool {
        *self == VersionRaise::default()
    }
}

impl RepositoryTable {
    pub fn new(hosts: toml::Table) -> Self {
        RepositoryTable {
            hosts,
            tag: Self::default_tag(),
            changes: Self::default_changes(),
            versioning: VersionRaise::default(),
            project: None,
        }
    }

    fn default_tag() -> String {
        "{name}/v{version}".to_owned()
    }

    fn default_changes() -> String {
        ".changes".to_owned()
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceTable {
    pub language: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub development: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectDefaultTable>,
}

/// `options` accepts ecosystem-specific keys.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct LanguageTable {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub select: Option<Select>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub tasks: IndexMap<String, TaskTable>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_manager: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub publish: bool,
    #[serde(flatten)]
    pub options: toml::Table,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectDefaultTable {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectTable {
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub latest: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip: Option<Vec<String>>,
}

impl ProjectTable {
    pub fn new(kind: Kind) -> Self {
        ProjectTable {
            kind,
            release: None,
            latest: false,
            tag: None,
            uses: Vec::new(),
            changelog: None,
            skip: None,
        }
    }
}

#[derive(
    Clone, Copy, Debug, Deserialize, Display, EnumString, Eq, PartialEq, Serialize, VariantNames,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum Kind {
    App,
    Site,
    Library,
}

impl Kind {
    pub fn parse(text: &str) -> Result<Self> {
        text.parse()
            .map_err(|_| anyhow!("`{text}` is not a kind: {}", Kind::VARIANTS.join(", ")))
    }
}

impl File {
    pub fn read(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;

        Self::parse(&text, &path.display().to_string())
    }

    pub fn read_all(
        tree: &FileTree<'_>,
        overlay: &[(PathBuf, String)],
    ) -> Result<BTreeMap<PathBuf, (PathBuf, File)>> {
        let is_file = |path: &Path| path.file_name().is_some_and(|name| name == FILE_NAME);
        let folder = |path: &Path| path.parent().unwrap_or(Path::new("")).to_path_buf();
        let mut files = BTreeMap::new();

        for path in tree.files(Path::new(""), is_file) {
            let text = std::fs::read_to_string(tree.root().join(&path))
                .with_context(|| format!("reading {}", path.to_slash()))?;
            let file = File::parse(&text, &path.to_slash())?;

            files.insert(folder(&path), (path, file));
        }

        for (path, text) in overlay.iter().filter(|(path, _)| is_file(path)) {
            files.insert(
                folder(path),
                (path.clone(), File::parse(text, &path.to_slash())?),
            );
        }

        Ok(files)
    }

    pub fn parse(text: &str, origin: &str) -> Result<Self> {
        toml::from_str(text).with_context(|| format!("{origin} is not a valid reman.toml"))
    }

    pub fn render(&self) -> Result<String> {
        Ok(toml::to_string(self)?)
    }
}
