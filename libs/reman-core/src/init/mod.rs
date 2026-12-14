mod matcher;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result};
use indexmap::IndexMap;
use jiff::civil::Date;
use matcher::KindRuleSet;
use reman_es_core::{FIRST_VERSION, Package};

use crate::changes::ReleaseRecord;
use crate::config::{self, File, Kind, ProjectTable, RepositoryTable, WorkspaceTable};
use crate::edits::FileEditSet;
use crate::language::Language;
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
    present: BTreeSet<PathBuf>,
    files: BTreeMap<PathBuf, File>,
    edits: FileEditSet,
    dev_packages: Vec<String>,
}

impl<'a> Initializer<'a> {
    pub fn run(reman: &'a Reman, options: &'a InitOptions) -> Result<InitOutcome> {
        let root = reman.root();
        let tree = reman.tree(root).files(Path::new(""), |_| true);
        let present = tree
            .iter()
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name == config::FILE_NAME)
            })
            .map(|path| path.parent().map(Path::to_path_buf).unwrap_or_default())
            .collect();
        let mut initializer = Initializer {
            reman,
            root,
            options,
            rules: KindRuleSet::new(options)?,
            present,
            files: BTreeMap::new(),
            edits: FileEditSet::new(reman.tree(root)),
            dev_packages: Vec::new(),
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
        if self.present.contains(Path::new("")) {
            return Ok(());
        }

        let checkout = self.reman.open(None)?;
        let host = match checkout.remote_url()? {
            Some(remote_url) => self.find_host(&remote_url)?,
            None => None,
        };
        let root_file = self.files.entry(PathBuf::new()).or_default();

        root_file.catalogs.clone_from(&self.options.catalogs);
        root_file.repository = Some(RepositoryTable::new(checkout.name(), host));

        Ok(())
    }

    /// The first host whose worker recognizes the remote.
    fn find_host(&self, remote_url: &str) -> Result<Option<String>> {
        for host in self.reman.hosts() {
            if host.find_repository(remote_url)?.is_some() {
                return Ok(Some(host.name().to_owned()));
            }
        }

        Ok(None)
    }

    /// When multiple ecosystems or package managers discover a folder, the first one defines its workspace.
    fn add_workspaces(&mut self, tree: &[PathBuf]) -> Result<()> {
        let languages = self.reman.languages();
        let build_folders = languages.build_folders();

        for language in languages.all() {
            let mut workspace_lists = Vec::new();

            if language.has_discovery() {
                workspace_lists.push(language.find_workspaces(build_folders, tree)?);
            }

            for manager in languages.package_managers_of(language) {
                workspace_lists.push(manager.find_workspaces(build_folders, tree)?);
            }

            for folders in workspace_lists {
                for folder in folders {
                    if self.present.contains(&folder) || self.rules.is_dev_folder(&folder) {
                        continue;
                    }

                    let workspaces = &mut self.files.entry(folder).or_default().workspace.0;

                    if !workspaces
                        .iter()
                        .any(|workspace| workspace.language == language.name())
                    {
                        workspaces.push(WorkspaceTable {
                            language: language.name().to_owned(),
                            prefix: None,
                            development: false,
                            project: None,
                        });
                    }
                }
            }
        }

        Ok(())
    }

    fn add_projects(&mut self, repository: &Repository) -> Result<()> {
        let mut packages_without_version = IndexMap::<&Language, Vec<&Package>>::new();

        for node in repository
            .nodes
            .iter()
            .filter(|node| !self.present.contains(node.path()))
        {
            let kind = if repository.workspaces[node.workspace].development {
                None
            } else {
                self.rules.kind_of(node)
            };
            let Some(kind) = kind else {
                self.dev_packages.push(node.id.clone());
                continue;
            };

            self.files
                .entry(node.path().to_path_buf())
                .or_default()
                .project = Some(ProjectTable::new(kind));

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
        let with_projects = repository
            .nodes
            .iter()
            .filter(|node| {
                node.is_project()
                    || self
                        .files
                        .get(node.path())
                        .is_some_and(|file| file.project.is_some())
            })
            .map(|node| repository.workspaces[node.workspace].path.clone())
            .collect::<BTreeSet<_>>();

        self.files
            .retain(|folder, file| file.workspace.is_empty() || with_projects.contains(folder));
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
        self.files
            .iter()
            .map(|(folder, file)| Ok((folder.join(config::FILE_NAME), file.render()?)))
            .collect()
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

        InitOutcome {
            edits: self.edits,
            report,
        }
    }
}
