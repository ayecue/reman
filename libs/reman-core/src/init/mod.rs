mod matcher;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use anyhow::{Context, Result};
use indexmap::IndexMap;
use jiff::civil::Date;
use matcher::KindRuleSet;
use reman_es_core::{FIRST_VERSION, Package, PathExt};

use crate::changes::ReleaseRecord;
use crate::config::{self, File, Kind, ProjectTable, RepositoryTable, WorkspaceTable};
use crate::edits::FileEditSet;
use crate::language::Language;
use crate::package_manager::PackageManager;
use crate::release::changelog::Changelog;
use crate::reman::Reman;
use crate::repository::Repository;

pub struct InitOptions {
    pub date: Date,
    /// The catalogs of `reman.lock`, which the root reman.toml names.
    pub catalogs: BTreeMap<String, String>,
    pub kinds: Vec<KindPattern>,
    pub dev: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct KindPattern {
    pub kind: Kind,
    pub pattern: String,
}

impl FromStr for KindPattern {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let (kind, pattern) = text.split_once('=').context("expected KIND=PATTERN")?;

        Ok(KindPattern {
            kind: Kind::parse(kind)?,
            pattern: pattern.to_owned(),
        })
    }
}

pub struct InitOutcome {
    pub edits: FileEditSet,
    pub report: String,
}

pub struct Initializer<'a> {
    reman: &'a Reman,
    root: &'a Path,
    options: &'a InitOptions,
    rules: KindRuleSet,
    current_files: BTreeMap<PathBuf, File>,
    new_files: BTreeMap<PathBuf, File>,
    additions: BTreeMap<PathBuf, File>,
    edits: FileEditSet,
    dev_packages: Vec<String>,
    duplicate_package_workspaces: BTreeSet<String>,
}

impl<'a> Initializer<'a> {
    pub fn run(reman: &'a Reman, options: &'a InitOptions) -> Result<InitOutcome> {
        let root = reman.root();
        let tree = reman.tree(root).files(Path::new(""), |_| true);
        let current_files = tree
            .iter()
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name == config::FILE_NAME)
            })
            .map(|path| {
                Ok((
                    path.parent().map(Path::to_path_buf).unwrap_or_default(),
                    File::read(&root.join(path))?,
                ))
            })
            .collect::<Result<_>>()?;
        let mut initializer = Initializer {
            reman,
            root,
            options,
            rules: KindRuleSet::new(options)?,
            current_files,
            new_files: BTreeMap::new(),
            additions: BTreeMap::new(),
            edits: FileEditSet::new(reman.tree(root)),
            dev_packages: Vec::new(),
            duplicate_package_workspaces: BTreeSet::new(),
        };

        initializer.add_repository()?;
        initializer.add_workspaces(&tree)?;

        let repository = reman.load_with(&initializer.file_texts()?)?;

        initializer.add_projects(&repository)?;
        initializer.drop_dev_workspaces(&repository);

        for (path, text) in initializer.file_texts()? {
            initializer.edits.write(&path, text);
        }

        initializer.add_record(&repository)?;
        initializer.add_changelogs()?;

        Ok(initializer.into_outcome())
    }

    fn add_repository(&mut self) -> Result<()> {
        let current = self.current_files.get(Path::new(""));

        if current.is_some_and(|file| file.repository.is_some()) {
            return Ok(());
        }

        let checkout = self.reman.open(None)?;
        let host = match checkout.remote_url()? {
            Some(remote_url) => self.find_host(&remote_url)?,
            None => None,
        };
        let root_file = if current.is_some() {
            self.additions.entry(PathBuf::new()).or_default()
        } else {
            let root_file = self.new_files.entry(PathBuf::new()).or_default();

            root_file.catalogs.clone_from(&self.options.catalogs);

            root_file
        };

        root_file.repository = Some(RepositoryTable::new(checkout.name(), host));

        Ok(())
    }

    fn find_host(&self, remote_url: &str) -> Result<Option<String>> {
        for host in self.reman.hosts() {
            if host.find_repository(remote_url)?.is_some() {
                return Ok(Some(host.name().to_owned()));
            }
        }

        Ok(None)
    }

    /// Discovery order decides which ecosystem or package manager defines a folder's workspace. A candidate whose
    /// packages a workspace of the same language already reads is omitted; one that would read a package of another
    /// language's workspace is omitted for review.
    fn add_workspaces(&mut self, tree: &[PathBuf]) -> Result<()> {
        let reman = self.reman;
        let languages = reman.languages();
        let build_folders = languages.build_folders();
        let mut package_languages = self.read_workspace_package_languages()?;

        for language in languages.all() {
            let mut workspace_candidates = Vec::new();

            if language.has_discovery() {
                workspace_candidates.push((None, language.find_workspaces(build_folders, tree)?));
            }

            for manager in languages.package_managers_of(language) {
                workspace_candidates.push((
                    Some(Arc::clone(manager)),
                    manager.find_workspaces(build_folders, tree)?,
                ));
            }

            for (manager, folders) in workspace_candidates {
                for folder in folders {
                    if self.rules.is_dev_folder(&folder) || self.has_workspace(&folder, language) {
                        continue;
                    }

                    let packages = self.read_packages(language, manager.as_deref(), &folder)?;
                    let reader_languages = packages
                        .iter()
                        .map(|package| package_languages.get(package))
                        .collect::<Vec<_>>();

                    if !packages.is_empty()
                        && reader_languages
                            .iter()
                            .all(|reader| reader.is_some_and(|name| name == language.name()))
                    {
                        continue;
                    }

                    if reader_languages.iter().any(Option::is_some) {
                        self.duplicate_package_workspaces
                            .insert(format!("{} ({language})", folder.describe_folder()));

                        continue;
                    }

                    package_languages.extend(
                        packages
                            .into_iter()
                            .map(|package| (package, language.name().to_owned())),
                    );

                    let file = if self.current_files.contains_key(&folder) {
                        self.additions.entry(folder).or_default()
                    } else {
                        self.new_files.entry(folder).or_default()
                    };

                    file.workspace.0.push(WorkspaceTable {
                        language: language.name().to_owned(),
                        prefix: None,
                        development: false,
                        project: None,
                    });
                }
            }
        }

        Ok(())
    }

    fn has_workspace(&self, folder: &Path, language: &Language) -> bool {
        [&self.current_files, &self.additions, &self.new_files]
            .into_iter()
            .filter_map(|files| files.get(folder))
            .flat_map(|file| &file.workspace.0)
            .any(|workspace| workspace.language == language.name())
    }

    fn read_workspace_package_languages(&self) -> Result<BTreeMap<PathBuf, String>> {
        let languages = self.reman.languages();
        let package_manager_setting = |language: &Language| {
            self.current_files
                .get(Path::new(""))
                .and_then(|root| root.languages.get(language.name()))
                .and_then(|table| table.package_manager.as_deref())
        };
        let mut package_languages = BTreeMap::new();

        for (folder, file) in &self.current_files {
            for workspace in &file.workspace.0 {
                let language = languages.find(&workspace.language)?;
                let manager = languages
                    .select_package_managers(
                        &language,
                        package_manager_setting(&language),
                        std::slice::from_ref(folder),
                    )?
                    .pop()
                    .flatten();

                for package in self.read_packages(&language, manager.as_deref(), folder)? {
                    package_languages.insert(package, language.name().to_owned());
                }
            }
        }

        Ok(package_languages)
    }

    fn read_packages(
        &self,
        language: &Language,
        manager: Option<&PackageManager>,
        folder: &Path,
    ) -> Result<Vec<PathBuf>> {
        let build_folders = self.reman.languages().build_folders();
        let folders = [folder.to_owned()];
        let workspaces = match manager {
            Some(manager) => manager.read_packages(build_folders, &folders),
            None => language.read_packages(build_folders, &folders),
        }
        .with_context(|| {
            format!(
                "reading the {language} workspace {}",
                folder.describe_folder()
            )
        })?;

        Ok(workspaces
            .into_iter()
            .flatten()
            .map(|package| package.path)
            .collect())
    }

    fn add_projects(&mut self, repository: &Repository) -> Result<()> {
        let mut packages_without_version = IndexMap::<&Language, Vec<&Package>>::new();

        let new_workspaces = self
            .new_files
            .iter()
            .chain(&self.additions)
            .filter(|(_, file)| !file.workspace.is_empty())
            .map(|(folder, _)| folder.clone())
            .collect::<BTreeSet<_>>();

        for node in repository.nodes.iter().filter(|node| {
            self.current_files.get(node.path()).is_none_or(|file| {
                file.project.is_none()
                    && new_workspaces.contains(&repository.workspaces[node.workspace].path)
            })
        }) {
            let kind = if repository.workspaces[node.workspace].development {
                None
            } else {
                self.rules.kind_of(node)
            };
            let Some(kind) = kind else {
                self.dev_packages.push(node.id.clone());
                continue;
            };

            let files = if self.current_files.contains_key(node.path()) {
                &mut self.additions
            } else {
                &mut self.new_files
            };

            files.entry(node.path().to_path_buf()).or_default().project =
                Some(ProjectTable::new(kind));

            packages_without_version
                .entry(&node.language)
                .or_default()
                .push(&node.package);
        }

        for (language, packages) in packages_without_version {
            for (path, text) in language
                .create_version_files(&packages)?
                .into_iter()
                .flatten()
            {
                self.edits.write(&path, text);
            }
        }

        Ok(())
    }

    fn drop_dev_workspaces(&mut self, repository: &Repository) {
        let project_folders = repository
            .nodes
            .iter()
            .filter(|node| {
                node.is_project()
                    || [&self.new_files, &self.additions].iter().any(|files| {
                        files
                            .get(node.path())
                            .is_some_and(|file| file.project.is_some())
                    })
            })
            .map(|node| repository.workspaces[node.workspace].path.clone())
            .collect::<BTreeSet<_>>();

        for files in [&mut self.new_files, &mut self.additions] {
            files.retain(|folder, file| {
                file.workspace.is_empty() || project_folders.contains(folder)
            });
        }
    }

    fn add_record(&mut self, repository: &Repository) -> Result<()> {
        let path = repository.changes().record_path();

        if self.root.join(&path).exists() {
            return Ok(());
        }

        let repository = self.reman.load_with(&self.edits.writes())?;
        let mut record = ReleaseRecord {
            date: self.options.date,
            ..ReleaseRecord::default()
        };

        for (_, node) in repository.projects() {
            let version = node
                .package
                .version
                .clone()
                .unwrap_or_else(|| FIRST_VERSION.to_owned());

            record.versions.insert(node.id.clone(), version);
        }

        self.edits.write(&path, record.render()?);

        Ok(())
    }

    fn add_changelogs(&mut self) -> Result<()> {
        let repository = self.reman.load_with(&self.edits.writes())?;

        for (_, node) in repository.projects() {
            let path = node.changelog();

            if !self.root.join(&path).exists() {
                self.edits.write(&path, Changelog::create_empty(&node.name));
            }
        }

        Ok(())
    }

    fn file_texts(&self) -> Result<Vec<(PathBuf, String)>> {
        let mut texts = self
            .new_files
            .iter()
            .map(|(folder, file)| Ok((folder.join(config::FILE_NAME), file.render()?)))
            .collect::<Result<Vec<_>>>()?;

        for (folder, addition) in &self.additions {
            let path = folder.join(config::FILE_NAME);
            let text = std::fs::read_to_string(self.root.join(&path))
                .with_context(|| format!("reading {}", path.to_slash()))?;

            texts.push((
                path.clone(),
                File::add_tables(&text, &path.to_slash(), addition)?,
            ));
        }

        Ok(texts)
    }

    fn into_outcome(self) -> InitOutcome {
        let mut report = String::new();

        if !self.dev_packages.is_empty() {
            let _ = writeln!(
                report,
                "No [project] (development only), review: {}",
                self.dev_packages.join(", ")
            );
        }

        if !self.duplicate_package_workspaces.is_empty() {
            let _ = writeln!(
                report,
                "No workspace added that reads the packages of another, review: {}",
                self.duplicate_package_workspaces
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }

        InitOutcome {
            edits: self.edits,
            report,
        }
    }
}
