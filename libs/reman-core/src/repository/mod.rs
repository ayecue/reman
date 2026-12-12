mod graph;
mod node;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
pub use graph::{Edge, Input, Via};
use indexmap::IndexMap;
pub use node::{Node, Workspace};
use reman_es_core::{FileTree, PathExt};
use reman_host_core::Host;
use reman_vcs_core::Checkout;

use crate::changes::ChangeFolder;
use crate::config::{
    self, File, LanguageTable, ProjectBase, RepositoryTable, Select, TaskTable, WorkspaceTable,
};
use crate::language::Language;
use crate::reman::Reman;

pub struct Repository {
    pub reman: Reman,
    pub root: PathBuf,
    pub settings: RepositoryTable,
    pub tasks: IndexMap<String, TaskTable>,
    pub languages: IndexMap<Language, LanguageTable>,
    pub workspaces: Vec<Workspace>,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub inputs: Vec<Input>,
    pub problems: Vec<Problem>,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Problem {
    pub error: bool,
    pub message: String,
}

impl Problem {
    pub fn create_error(message: String) -> Self {
        Problem {
            error: true,
            message,
        }
    }
}

impl Repository {
    pub fn find(reman: &Reman, start: &Path) -> Result<Self> {
        Self::load_with(reman, &Self::find_root(start)?, &[])
    }

    pub fn find_root(start: &Path) -> Result<PathBuf> {
        let mut folder = (std::env::current_dir()?.join(start)).normalize();

        loop {
            let candidate = folder.join(config::FILE_NAME);

            if candidate.is_file() && File::read(&candidate)?.repository.is_some() {
                return Ok(folder);
            }

            if !folder.pop() {
                bail!(
                    "no reman.toml with [repository] in {} or above",
                    start.display()
                );
            }
        }
    }

    pub fn load_with(reman: &Reman, root: &Path, overlay: &[(PathBuf, String)]) -> Result<Self> {
        let root = root.normalize();
        let mut files = File::read_all(&reman.tree(&root), overlay)?;
        let Some((_, root_file)) = files.remove(Path::new("")) else {
            bail!("{} has no reman.toml", root.display());
        };
        let Some(settings) = root_file.repository else {
            bail!("the root reman.toml has no [repository]");
        };

        if root_file.project.is_some() {
            bail!("the root reman.toml declares no [project]");
        }

        let reman = &reman.with_plugins(&root, &root_file.plugins)?;

        Self::check_hosts(reman, &settings)?;

        let mut languages = IndexMap::new();

        for (name, table) in root_file.languages {
            let language = reman
                .languages()
                .find(&name)
                .with_context(|| format!("{}: [languages.{name}]", config::FILE_NAME))?;

            language
                .check_options(&table.options)
                .map_err(|error| anyhow!("[languages.{language}]: {error:#}"))?;
            Self::check_task_languages(reman, &table.tasks, Path::new(config::FILE_NAME))?;
            languages.insert(language, table);
        }

        Self::check_task_languages(reman, &root_file.tasks, Path::new(config::FILE_NAME))?;

        let root_defaults = ProjectBase::create_root_defaults()
            .overlay(settings.project.as_ref(), Path::new(config::FILE_NAME));
        let mut workspaces = Vec::new();

        // The root's tasks are the repository's; `[languages.<name>.tasks]` add tasks to a workspace at the root.
        if let Some(workspace) = &root_file.workspace {
            workspaces.push(Self::create_workspace(
                reman,
                &languages,
                &root_defaults,
                (&root, Path::new(""), Path::new(config::FILE_NAME)),
                workspace,
                IndexMap::new(),
            )?);
        }

        for (folder, (path, file)) in &files {
            if file.repository.is_some() {
                bail!("{}: only the root declares [repository]", path.display());
            }

            if !file.languages.is_empty() {
                bail!("{}: only the root declares [languages]", path.display());
            }

            if !file.plugins.is_empty() {
                bail!("{}: only the root declares [plugins]", path.display());
            }

            Self::check_task_languages(reman, &file.tasks, path)?;

            if let Some(workspace) = &file.workspace {
                workspaces.push(Self::create_workspace(
                    reman,
                    &languages,
                    &root_defaults,
                    (&root, folder, path),
                    workspace,
                    if file.project.is_none() {
                        file.tasks.clone()
                    } else {
                        IndexMap::new()
                    },
                )?);
            }
        }

        let mut nodes: Vec<Node> = Vec::new();
        let mut by_path = BTreeMap::<PathBuf, usize>::new();

        let tree = reman.tree(&root);

        for (index, workspace) in workspaces.iter().enumerate() {
            let packages = workspace
                .discovery()?
                .packages(&tree, &workspace.path)
                .with_context(|| {
                    format!(
                        "reading the {} workspace {}",
                        workspace.language,
                        workspace.path.to_slash()
                    )
                })?;

            for package in packages {
                if let Some(other) = by_path.get(&package.path) {
                    bail!(
                        "{} is a package of both {} and {}",
                        package.path.display(),
                        workspaces[nodes[*other].workspace].path.display(),
                        workspace.path.display()
                    );
                }

                let (project, tasks) = match files.get(&package.path) {
                    Some((path, file)) if file.project.is_some() => (
                        Some(
                            workspace
                                .defaults
                                .resolve_project_settings(file.project.as_ref().unwrap(), path)?,
                        ),
                        file.tasks.clone(),
                    ),
                    _ => (None, IndexMap::new()),
                };

                by_path.insert(package.path.clone(), nodes.len());
                nodes.push(Node {
                    id: format!("{}/{}", workspace.prefix, package.name),
                    name: package.name.clone(),
                    language: workspace.language.clone(),
                    workspace: index,
                    defaults: workspace.defaults.clone(),
                    package,
                    project,
                    tasks,
                });
            }
        }

        let mut ids = BTreeSet::new();

        if let Some(node) = nodes.iter().find(|node| !ids.insert(node.id.as_str())) {
            bail!("two packages are {}", node.id);
        }

        let problems = files
            .iter()
            .filter(|(folder, (_, file))| file.project.is_some() && !by_path.contains_key(*folder))
            .map(|(folder, (path, _))| {
                Problem::create_error(match Workspace::find_closest(&workspaces, folder) {
                    None => format!("{}: a [project] outside every [workspace]", path.display()),
                    Some(workspace) => format!(
                        "{}: no package of the {} workspace {} lives here",
                        path.display(),
                        workspaces[workspace].language,
                        workspaces[workspace].path.display()
                    ),
                })
            })
            .collect();
        let mut repository = Repository {
            reman: reman.clone(),
            root,
            settings,
            tasks: root_file.tasks,
            languages,
            workspaces,
            nodes,
            edges: Vec::new(),
            inputs: Vec::new(),
            problems,
            files: files.into_values().map(|(path, _)| path).collect(),
        };

        repository.link(&by_path);

        Ok(repository)
    }

    pub fn resolve(&self, name: &str) -> Result<usize> {
        if let Some(index) = self.nodes.iter().position(|node| node.id == name) {
            return Ok(index);
        }

        let matches = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.name == name)
            .collect::<Vec<_>>();

        match matches.as_slice() {
            [(index, _)] => Ok(*index),
            [] => bail!("no package is `{name}`"),
            _ => bail!(
                "`{name}` is ambiguous: {}",
                matches
                    .iter()
                    .map(|(_, node)| node.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    pub fn display_name(&self, node: usize) -> &str {
        let name = &self.nodes[node].name;

        if self
            .nodes
            .iter()
            .filter(|other| &other.name == name)
            .count()
            > 1
        {
            &self.nodes[node].id
        } else {
            name
        }
    }

    pub fn projects(&self) -> impl Iterator<Item = (usize, &Node)> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.is_project())
    }

    pub fn changes(&self) -> ChangeFolder<'_> {
        ChangeFolder::new(self, PathBuf::from(&self.settings.changes))
    }

    pub fn tree(&self) -> FileTree<'_> {
        self.reman.tree(&self.root)
    }

    pub fn open_checkout(&self) -> Result<Box<dyn Checkout>> {
        self.reman.open(&self.root)
    }

    pub fn host(&self) -> Option<(&dyn Host, &str)> {
        self.settings.hosts.iter().find_map(|(name, repository)| {
            Some((&**self.reman.find_host(name)?, repository.as_str()?))
        })
    }

    pub fn workspace_paths(&self, language: &Language) -> Vec<PathBuf> {
        self.workspaces
            .iter()
            .filter(|workspace| workspace.language == *language)
            .map(|workspace| workspace.path.clone())
            .collect()
    }

    /// Falls back to the package manager or ecosystem when `[languages.<name>]` has no `select`.
    pub fn select(&self, workspace: usize) -> Option<&Select> {
        let workspace = &self.workspaces[workspace];

        self.languages
            .get(&workspace.language)
            .and_then(|language| language.select.as_ref())
            .or(workspace.task_defaults.select.as_ref())
    }

    fn create_workspace(
        reman: &Reman,
        languages: &IndexMap<Language, LanguageTable>,
        root_defaults: &ProjectBase,
        (root, folder, path): (&Path, &Path, &Path),
        workspace: &WorkspaceTable,
        tasks: IndexMap<String, TaskTable>,
    ) -> Result<Workspace> {
        let language = reman
            .languages()
            .find(&workspace.language)
            .with_context(|| path.display().to_string())?;
        let setting = languages
            .get(&language)
            .and_then(|table| table.package_manager.as_deref());
        let package_manager = reman
            .languages()
            .select_package_manager(&language, setting, root, folder)?;
        let mut task_defaults = language.task_defaults()?;

        if let Some(manager) = &package_manager {
            task_defaults.extend(manager.task_defaults()?);
        }

        Ok(Workspace {
            path: folder.to_owned(),
            prefix: workspace
                .prefix
                .clone()
                .unwrap_or_else(|| language.prefix().to_owned()),
            language,
            package_manager,
            task_defaults,
            development: workspace.development,
            defaults: root_defaults.overlay(workspace.project.as_ref(), path),
            tasks,
            origin: path.to_owned(),
        })
    }

    fn check_hosts(reman: &Reman, settings: &RepositoryTable) -> Result<()> {
        for (name, repository) in &settings.hosts {
            if reman.find_host(name).is_none() {
                let names = reman
                    .hosts()
                    .iter()
                    .map(|host| host.name())
                    .collect::<Vec<_>>();

                bail!(
                    "[repository]: unknown key `{name}` (linked hosts: {})",
                    if names.is_empty() {
                        "none".to_owned()
                    } else {
                        names.join(", ")
                    }
                );
            }

            if !repository.is_str() {
                bail!("[repository]: `{name}` names the hosted repository, such as \"owner/name\"");
            }
        }

        Ok(())
    }

    fn check_task_languages(
        reman: &Reman,
        tasks: &IndexMap<String, TaskTable>,
        origin: &Path,
    ) -> Result<()> {
        for (key, task) in tasks {
            if let Some(name) = &task.language {
                reman
                    .languages()
                    .find(name)
                    .with_context(|| format!("{}: [tasks.{key}]", origin.display()))?;
            }
        }

        Ok(())
    }

    pub fn tag(&self, node: usize, version: &str) -> String {
        let node = &self.nodes[node];
        let template = node
            .project
            .as_ref()
            .and_then(|project| project.tag.as_deref())
            .unwrap_or(&self.settings.tag);

        template
            .replace("{name}", &node.name)
            .replace("{version}", version)
    }
}
