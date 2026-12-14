mod settings;
mod workspaces;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use indexmap::IndexMap;
use reman_es_core::{FileTree, PathExt};
pub use reman_es_core::{PackageFilter, Select, TaskTable};
use serde::{Deserialize, Serialize};
pub use settings::{ProjectDefaults, ProjectSettings, Setting};
use strum::{Display, EnumString, VariantNames};
pub use workspaces::WorkspaceList;

pub const FILE_NAME: &str = "reman.toml";

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositoryTable>,
    #[serde(default, skip_serializing_if = "WorkspaceList::is_empty")]
    pub workspace: WorkspaceList,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectTable>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub languages: IndexMap<String, LanguageTable>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub tasks: IndexMap<String, TaskTable>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub catalogs: BTreeMap<String, String>,
    /// Projects of any language that release at one version.
    #[serde(
        default,
        rename = "version-groups",
        skip_serializing_if = "IndexMap::is_empty"
    )]
    pub version_groups: IndexMap<String, VersionGroupTable>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VersionGroupTable {
    /// Globs over project IDs, such as `ts/@typeport/*`.
    pub projects: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RepositoryTable {
    pub vcs: String,
    /// Without it, the host whose worker recognizes the remote `origin`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default = "RepositoryTable::default_tag")]
    pub tag: String,
    #[serde(default = "RepositoryTable::default_changes")]
    pub changes: String,
    #[serde(default, skip_serializing_if = "VersionRaise::is_default")]
    pub versioning: VersionRaise,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectDefaultTable>,
}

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
    pub fn new(vcs: &str, host: Option<String>) -> Self {
        RepositoryTable {
            vcs: vcs.to_owned(),
            host,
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
    /// Without it, the package manager's default registry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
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
    /// Globs relative to the repository root: files `release publish` uploads to the app's release.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<String>,
    /// `release publish` uploads the package only from its file in `--packages`, never packing it from its sources.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prebuilt: bool,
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
            assets: Vec::new(),
            prebuilt: false,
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

    /// The file's text with the repository and project of `addition`, and its workspaces after the file's own; the
    /// other text stays unchanged. A file with one workspace then declares them all as `[[workspace]]`.
    pub fn add_tables(text: &str, origin: &str, addition: &File) -> Result<String> {
        let mut document = text
            .parse::<toml_edit::DocumentMut>()
            .with_context(|| format!("{origin} is not a valid reman.toml"))?;

        if let Some(repository) = &addition.repository {
            if document.contains_key("repository") {
                bail!("{origin} declares a [repository] already");
            }

            document["repository"] = toml_edit::Item::Table(Self::create_table(repository)?);
        }

        let mut tables = toml_edit::ArrayOfTables::new();

        match document.remove("workspace") {
            None => {}
            Some(toml_edit::Item::Table(table)) => tables.push(table),
            Some(toml_edit::Item::ArrayOfTables(file_tables)) => tables = file_tables,
            Some(_) => bail!("{origin}: `workspace` must be a table"),
        }

        for workspace in &addition.workspace.0 {
            tables.push(Self::create_table(workspace)?);
        }

        match tables.len() {
            0 => {}
            1 => {
                document["workspace"] =
                    toml_edit::Item::Table(tables.get(0).expect("one table").clone());
            }
            _ => document["workspace"] = toml_edit::Item::ArrayOfTables(tables),
        }

        if let Some(project) = &addition.project {
            if document.contains_key("project") {
                bail!("{origin} declares a [project] already");
            }

            document["project"] = toml_edit::Item::Table(Self::create_table(project)?);
        }

        Ok(document.to_string())
    }

    fn create_table(value: &impl Serialize) -> Result<toml_edit::Table> {
        Ok(toml::to_string(value)?
            .parse::<toml_edit::DocumentMut>()?
            .as_table()
            .clone())
    }
}
