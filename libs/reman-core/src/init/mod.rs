mod matcher;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result};
use jiff::civil::Date;
use matcher::KindTable;
use reman_es_core::{FIRST_VERSION, PackageDiscovery};

use crate::changes::ReleaseRecord;
use crate::config::{self, File, Kind, ProjectTable, RepositoryTable, WorkspaceTable};
use crate::edits::EditTable;
use crate::release::changelog::Changelog;
use crate::reman::Reman;
use crate::repository::Repository;

const UNKNOWN_REPOSITORY: &str = "owner/name";

pub struct InitOptions {
    pub date: Date,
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
    pub edits: EditTable,
    pub report: String,
}

pub struct Initializer<'a> {
    reman: &'a Reman,
    root: &'a Path,
    options: &'a InitOptions,
    rules: KindTable,
    present: BTreeSet<PathBuf>,
    files: BTreeMap<PathBuf, File>,
    edits: EditTable,
    dev_packages: Vec<String>,
}

impl<'a> Initializer<'a> {
    pub fn run(reman: &'a Reman, root: &'a Path, options: &'a InitOptions) -> Result<InitOutcome> {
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
            rules: KindTable::new(options)?,
            present,
            files: BTreeMap::new(),
            edits: EditTable::new(reman.tree(root)),
            dev_packages: Vec::new(),
        };

        initializer.add_repository();
        initializer.add_workspaces(&tree)?;

        let repository = Repository::load_with(reman, root, &initializer.file_texts()?)?;

        initializer.add_projects(&repository)?;
        initializer.drop_dev_workspaces(&repository);

        for (path, text) in initializer.file_texts()? {
            initializer.edits.write(&path, text);
        }

        initializer.add_record(&repository)?;
        initializer.add_changelogs()?;

        Ok(initializer.into_outcome())
    }

    fn add_repository(&mut self) {
        if self.present.contains(Path::new("")) {
            return;
        }

        let remote_url = self
            .reman
            .open(self.root)
            .ok()
            .and_then(|checkout| checkout.remote_url());
        let remote_repository =
            self.reman.hosts().iter().find_map(|host| {
                Some((host.name(), host.find_repository(remote_url.as_deref()?)?))
            });
        let mut hosts = toml::Table::new();

        if let Some((name, repository)) = remote_repository.or_else(|| {
            let host = self.reman.hosts().first()?;

            Some((host.name(), UNKNOWN_REPOSITORY.to_owned()))
        }) {
            hosts.insert(name.to_owned(), repository.into());
        }

        self.files.entry(PathBuf::new()).or_default().repository =
            Some(RepositoryTable::new(hosts));
    }

    /// When multiple ecosystems or package managers discover a folder, the first one defines its workspace.
    fn add_workspaces(&mut self, tree: &[PathBuf]) -> Result<()> {
        let languages = self.reman.languages();
        let file_tree = self.reman.tree(self.root);

        for language in languages.all() {
            let discoveries = language.discovery().into_iter().chain(
                languages
                    .package_managers_of(language)
                    .map(|manager| &**manager as &dyn PackageDiscovery),
            );

            for discovery in discoveries {
                for folder in discovery.find_workspaces(&file_tree, tree)? {
                    if self.present.contains(&folder) || self.rules.is_dev_folder(&folder) {
                        continue;
                    }

                    self.files
                        .entry(folder)
                        .or_default()
                        .workspace
                        .get_or_insert_with(|| WorkspaceTable {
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

    fn add_projects(&mut self, repository: &Repository) -> Result<()> {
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

            if let Some((path, text)) = node
                .language
                .version_scheme()
                .version_file(self.root, &node.package)?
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
            .retain(|folder, file| file.workspace.is_none() || with_projects.contains(folder));
    }

    fn add_record(&mut self, repository: &Repository) -> Result<()> {
        let path = repository.changes().record_path();

        if self.root.join(&path).exists() {
            return Ok(());
        }

        let repository = Repository::load_with(self.reman, self.root, &self.edits.writes())?;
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
        let repository = Repository::load_with(self.reman, self.root, &self.edits.writes())?;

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
