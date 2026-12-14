mod graph;
mod node;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
pub use graph::{Edge, Input, Via};
use indexmap::IndexMap;
pub use node::{Node, Workspace};
use reman_es_core::{FileTree, GlobMatcher, Package, PathExt, VersionSource};

use crate::changes::ChangeFolder;
use crate::checkout::Checkout;
use crate::config::{
    self, File, LanguageTable, ProjectDefaults, RepositoryTable, Select, TaskTable,
    VersionGroupTable, WorkspaceList, WorkspaceTable,
};
use crate::host::Host;
use crate::language::Language;
use crate::package_manager::PackageManager;
use crate::reman::Reman;

pub(crate) struct WorkspaceReader<'a> {
    pub path: &'a Path,
    pub language: &'a Language,
    pub package_manager: Option<&'a Arc<PackageManager>>,
}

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

struct WorkspaceSpec<'f> {
    folder: PathBuf,
    origin: PathBuf,
    table: &'f WorkspaceTable,
    tasks: IndexMap<String, TaskTable>,
}

impl Repository {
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

        Self::check_workers(reman, &settings)?;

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

        let root_defaults = ProjectDefaults::create_root_defaults()
            .overlay(settings.project.as_ref(), Path::new(config::FILE_NAME));
        let mut specs = Vec::new();

        // The root's tasks are the repository's; `[languages.<name>.tasks]` add tasks to a workspace at the root.
        Self::check_workspace_languages(&root_file.workspace, Path::new(config::FILE_NAME))?;

        for workspace in &root_file.workspace.0 {
            specs.push(WorkspaceSpec {
                folder: PathBuf::new(),
                origin: PathBuf::from(config::FILE_NAME),
                table: workspace,
                tasks: IndexMap::new(),
            });
        }

        for (folder, (path, file)) in &files {
            if file.repository.is_some() {
                bail!("{}: only the root declares [repository]", path.to_slash());
            }

            if !file.languages.is_empty() {
                bail!("{}: only the root declares [languages]", path.to_slash());
            }

            if !file.catalogs.is_empty() {
                bail!("{}: only the root declares [catalogs]", path.to_slash());
            }

            if !file.version_groups.is_empty() {
                bail!(
                    "{}: only the root declares [version-groups]",
                    path.to_slash()
                );
            }

            Self::check_task_languages(reman, &file.tasks, path)?;

            Self::check_workspace_languages(&file.workspace, path)?;

            if file.workspace.0.len() > 1 && file.project.is_none() && !file.tasks.is_empty() {
                bail!(
                    "{}: the [tasks] of several workspaces in one file would run in each; declare them in the root's [languages.<name>.tasks]",
                    path.to_slash()
                );
            }

            for workspace in &file.workspace.0 {
                specs.push(WorkspaceSpec {
                    folder: folder.clone(),
                    origin: path.clone(),
                    table: workspace,
                    tasks: if file.project.is_none() {
                        file.tasks.clone()
                    } else {
                        IndexMap::new()
                    },
                });
            }
        }

        let workspaces = Self::create_workspaces(reman, &languages, &root_defaults, specs)?;
        let readers = workspaces
            .iter()
            .map(|workspace| WorkspaceReader {
                path: &workspace.path,
                language: &workspace.language,
                package_manager: workspace.package_manager.as_ref(),
            })
            .collect::<Vec<_>>();
        let packages = Self::read_packages(reman, &readers)?;

        let mut nodes: Vec<Node> = Vec::new();
        let mut node_indexes_by_path = BTreeMap::<PathBuf, usize>::new();

        for (index, (workspace, packages)) in workspaces.iter().zip(packages).enumerate() {
            for package in packages {
                if let Some(other) = node_indexes_by_path.get(&package.path) {
                    let other = &workspaces[nodes[*other].workspace];

                    bail!(
                        "{} is a package of both the {} workspace {} and the {} workspace {}",
                        package.path.describe_folder(),
                        other.language,
                        other.path.describe_folder(),
                        workspace.language,
                        workspace.path.describe_folder()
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
                    None if package.path.as_os_str().is_empty() => (
                        root_file
                            .project
                            .as_ref()
                            .map(|project| {
                                workspace
                                    .defaults
                                    .resolve_project_settings(project, Path::new(config::FILE_NAME))
                            })
                            .transpose()?,
                        IndexMap::new(),
                    ),
                    _ => (None, IndexMap::new()),
                };

                node_indexes_by_path.insert(package.path.clone(), nodes.len());
                nodes.push(Node {
                    id: format!("{}/{}", workspace.prefix, package.name),
                    name: package.name.clone(),
                    language: workspace.language.clone(),
                    workspace: index,
                    defaults: workspace.defaults.clone(),
                    version_group: package.version_group.clone(),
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

        Self::assign_version_groups(&mut nodes, &root_file.version_groups)?;

        let root_path = PathBuf::from(config::FILE_NAME);
        let problems = files
            .iter()
            .map(|(folder, (path, file))| (folder, path, file.project.is_some()))
            .chain([(&PathBuf::new(), &root_path, root_file.project.is_some())])
            .filter(|(folder, _, has_project)| {
                *has_project && !node_indexes_by_path.contains_key(*folder)
            })
            .map(|(folder, path, _)| {
                Problem::create_error(match Workspace::find_closest(&workspaces, folder) {
                    None => format!("{}: a [project] outside every [workspace]", path.to_slash()),
                    Some(workspace) => format!(
                        "{}: the {} workspace {} has no package in this folder",
                        path.to_slash(),
                        workspaces[workspace].language,
                        workspaces[workspace].path.describe_folder()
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

        repository.link(&node_indexes_by_path);

        Ok(repository)
    }

    fn check_workspace_languages(workspaces: &WorkspaceList, path: &Path) -> Result<()> {
        for (index, workspace) in workspaces.0.iter().enumerate() {
            if workspaces.0[..index]
                .iter()
                .any(|other| other.language == workspace.language)
            {
                bail!(
                    "{}: two workspaces of the language {}",
                    path.to_slash(),
                    workspace.language
                );
            }
        }

        Ok(())
    }

    /// A project matches at most one `[version-groups]` table. An ecosystem's group joins its projects and all its
    /// packages into that table's group, so their shared version is written once.
    fn assign_version_groups(
        nodes: &mut [Node],
        groups: &IndexMap<String, VersionGroupTable>,
    ) -> Result<()> {
        let matchers = groups
            .iter()
            .map(|(name, group)| {
                GlobMatcher::new(&group.projects)
                    .map(|matcher| (name, matcher))
                    .with_context(|| format!("[version-groups.{name}]"))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut project_groups = BTreeMap::<usize, &String>::new();

        for (index, node) in nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.is_project())
        {
            let group_names = matchers
                .iter()
                .filter(|(_, matcher)| matcher.matches(&node.id))
                .map(|(name, _)| *name)
                .collect::<Vec<_>>();

            match group_names.as_slice() {
                [] => {}
                [name] if node.language.version_source() == VersionSource::History => bail!(
                    "{} is versioned by its history, so the version group {name} can't give it a version",
                    node.id
                ),
                [name] => {
                    project_groups.insert(index, name);
                }
                _ => bail!(
                    "{} is in the version groups {}: a project belongs to one",
                    node.id,
                    group_names
                        .iter()
                        .map(|name| name.as_str())
                        .collect::<Vec<_>>()
                        .join(" and ")
                ),
            }
        }

        if let Some((name, _)) = groups
            .iter()
            .find(|(name, _)| !project_groups.values().any(|other| other == name))
        {
            bail!("[version-groups.{name}] matches no project");
        }

        let mut ecosystem_group_parents = BTreeMap::<String, &String>::new();

        for (index, name) in &project_groups {
            let Some(group) = nodes[*index].package.version_group.clone() else {
                continue;
            };

            if let Some(other) = ecosystem_group_parents
                .insert(group.clone(), name)
                .filter(|other| other != name)
            {
                bail!(
                    "the packages of {group} share one version but are in the version groups {other} and {name}"
                );
            }
        }

        for (index, node) in nodes.iter_mut().enumerate() {
            let joint_group = node
                .package
                .version_group
                .as_deref()
                .and_then(|group| ecosystem_group_parents.get(group));

            if let Some(name) = project_groups.get(&index).or(joint_group) {
                node.version_group = Some((*name).clone());
            }
        }

        Ok(())
    }

    pub fn resolve(&self, name: &str) -> Result<usize> {
        self.find_node(name)?
            .with_context(|| format!("no package is `{name}`"))
    }

    /// `None` when no package has the id or name; an error when several have the name.
    pub fn find_node(&self, name: &str) -> Result<Option<usize>> {
        if let Some(index) = self.nodes.iter().position(|node| node.id == name) {
            return Ok(Some(index));
        }

        let matches = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.name == name)
            .collect::<Vec<_>>();

        match matches.as_slice() {
            [(index, _)] => Ok(Some(*index)),
            [] => Ok(None),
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

    pub fn open_checkout(&self) -> Result<Checkout> {
        self.reman.open(Some(&self.settings.vcs))
    }

    /// The configured host, or the one whose worker recognizes the remote `origin`, and the hosted repository the
    /// remote names; `None` without a remote that a host recognizes.
    pub fn host(&self) -> Result<Option<(&Host, String)>> {
        let remote_url = self.open_checkout()?.remote_url()?;

        if let Some(name) = &self.settings.host {
            let host = self
                .reman
                .find_host(name)
                .with_context(|| format!("no worker serves the host `{name}`"))?;
            let remote_url = remote_url.with_context(|| {
                format!("the repository has no remote `origin` for its host {name}")
            })?;
            let repository = host.find_repository(&remote_url)?.with_context(|| {
                format!("the remote `origin`, {remote_url}, names no repository on {name}")
            })?;

            return Ok(Some((&**host, repository)));
        }

        let Some(remote_url) = remote_url else {
            return Ok(None);
        };

        for host in self.reman.hosts() {
            if let Some(repository) = host.find_repository(&remote_url)? {
                return Ok(Some((&**host, repository)));
            }
        }

        Ok(None)
    }

    pub fn require_host(&self) -> Result<(&Host, String)> {
        if let Some(host) = self.host()? {
            return Ok(host);
        }

        match self.open_checkout()?.remote_url()? {
            Some(remote_url) => bail!(
                "no host's worker recognizes the remote `origin`, {remote_url}: point it at a hosted repository, or name the host in [repository] host"
            ),
            None => bail!(
                "the repository has no remote `origin`, which names its hosted repository: add one"
            ),
        }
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

    /// Package-manager selection uses one call per package manager.
    fn create_workspaces(
        reman: &Reman,
        languages: &IndexMap<Language, LanguageTable>,
        root_defaults: &ProjectDefaults,
        specs: Vec<WorkspaceSpec<'_>>,
    ) -> Result<Vec<Workspace>> {
        let mut language_specs = IndexMap::<Language, Vec<usize>>::new();
        let mut spec_languages = Vec::new();

        for (index, spec) in specs.iter().enumerate() {
            let language = reman
                .languages()
                .find(&spec.table.language)
                .with_context(|| spec.origin.to_slash())?;

            language_specs
                .entry(language.clone())
                .or_default()
                .push(index);
            spec_languages.push(language);
        }

        let mut package_managers = vec![None; specs.len()];

        for (language, indexes) in &language_specs {
            let setting = languages
                .get(language)
                .and_then(|table| table.package_manager.as_deref());
            let folders = indexes
                .iter()
                .map(|index| specs[*index].folder.clone())
                .collect::<Vec<_>>();
            let selection = reman
                .languages()
                .select_package_managers(language, setting, &folders)?;

            for (index, manager) in indexes.iter().zip(selection) {
                package_managers[*index] = manager;
            }
        }

        specs
            .into_iter()
            .zip(spec_languages)
            .zip(package_managers)
            .map(|((spec, language), package_manager)| {
                let mut task_defaults = language.task_defaults().clone();

                if let Some(manager) = &package_manager {
                    task_defaults.extend(manager.task_defaults().clone());
                }

                Ok(Workspace {
                    prefix: spec
                        .table
                        .prefix
                        .clone()
                        .unwrap_or_else(|| language.prefix().to_owned()),
                    path: spec.folder,
                    language,
                    package_manager,
                    task_defaults,
                    development: spec.table.development,
                    defaults: root_defaults.overlay(spec.table.project.as_ref(), &spec.origin),
                    tasks: spec.tasks,
                    origin: spec.origin,
                })
            })
            .collect()
    }

    /// Reads each ecosystem or package manager in one call.
    pub(crate) fn read_packages(
        reman: &Reman,
        workspaces: &[WorkspaceReader<'_>],
    ) -> Result<Vec<Vec<Package>>> {
        let mut reader_workspaces = IndexMap::<(String, Option<String>), Vec<usize>>::new();

        for (index, workspace) in workspaces.iter().enumerate() {
            let reader = match &workspace.package_manager {
                Some(manager) => (
                    workspace.language.name().to_owned(),
                    Some(manager.name().to_owned()),
                ),
                None if workspace.language.has_discovery() => {
                    (workspace.language.name().to_owned(), None)
                }
                None => bail!(
                    "{}: {} needs a package manager",
                    workspace.path.describe_folder(),
                    workspace.language
                ),
            };

            reader_workspaces.entry(reader).or_default().push(index);
        }

        let build_folders = reman.languages().build_folders();
        let mut packages = vec![Vec::new(); workspaces.len()];

        for indexes in reader_workspaces.values() {
            let first = &workspaces[indexes[0]];
            let folders = indexes
                .iter()
                .map(|index| workspaces[*index].path.to_owned())
                .collect::<Vec<_>>();
            let describe = || {
                format!(
                    "reading the {} workspaces {}",
                    first.language,
                    folders
                        .iter()
                        .map(|folder| folder.to_slash())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let packages_by_workspace = match first.package_manager {
                Some(manager) => manager.read_packages(build_folders, &folders),
                None => first.language.read_packages(build_folders, &folders),
            }
            .with_context(describe)?;

            if packages_by_workspace.len() != indexes.len() {
                bail!(
                    "{}: the worker returned results for {} workspaces",
                    describe(),
                    packages_by_workspace.len()
                );
            }

            for (index, workspace_packages) in indexes.iter().zip(packages_by_workspace) {
                packages[*index] = workspace_packages;
            }
        }

        Ok(packages)
    }

    fn check_workers(reman: &Reman, settings: &RepositoryTable) -> Result<()> {
        reman
            .open(Some(&settings.vcs))
            .context("[repository] vcs")?;

        if let Some(host) = &settings.host
            && reman.find_host(host).is_none()
        {
            let names = reman
                .hosts()
                .iter()
                .map(|host| host.name())
                .collect::<Vec<_>>();

            bail!(
                "[repository] host: no worker serves the host `{host}` (served: {})",
                if names.is_empty() {
                    "none".to_owned()
                } else {
                    names.join(", ")
                }
            );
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
                    .with_context(|| format!("{}: [tasks.{key}]", origin.to_slash()))?;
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
