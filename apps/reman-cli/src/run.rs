use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::Parser;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use reman_core::check::{Check, Report};
use reman_core::dependencies::{DependencyUpdate, DependencyVersionSet, LockUpdate};
use reman_core::diff::Diff;
use reman_core::init::{InitOptions, Initializer};
use reman_core::release::plan::Plan;
use reman_core::release::{Preparation, PublishOptions, PublishSelection, Publisher, VariableSet};
use reman_core::repository::Repository;
use reman_core::show::{GraphFormat, GraphView, ProjectView};
use reman_core::tasks::{self, Mode, RunOptions, Selection};
use reman_core::{Reman, config};
use reman_es_core::{Argument, PathExt};
use reman_worker_manager::{
    CatalogFolder, FileUrl, WorkerLock, WorkerManager, WorkerStore, WorkerUpdate,
};

use super::{Cli, Command, DependenciesCommand, ReleaseCommand, TaskOptions, WorkersCommand};

impl Cli {
    /// The catalog of reman's own workers, for a root reman.toml without [catalogs].
    const DEFAULT_CATALOG: (&str, &str) = (
        "reman",
        "https://github.com/ayecue/reman/releases/latest/download/reman-catalog.json",
    );

    pub fn execute() -> ExitCode {
        match Cli::parse().run() {
            Ok(code) => code,
            Err(error) => {
                eprintln!("error: {error:#}");

                ExitCode::FAILURE
            }
        }
    }

    fn run(self) -> Result<ExitCode> {
        match self.command {
            Command::Workers(command) => {
                command.run(&Self::find_worker_root(&self.root)?)?;

                Ok(ExitCode::SUCCESS)
            }
            Command::Init {
                kinds,
                dev,
                dry_run,
            } => {
                let root = Self::find_worker_root(&self.root)?;

                if !root.join(WorkerLock::FILE_NAME).exists() {
                    if dry_run {
                        bail!(
                            "{} is missing: run `reman workers update` and `reman workers install` first, or `reman init` without --dry-run, which runs them",
                            WorkerLock::FILE_NAME
                        );
                    }

                    println!(
                        "{} is missing: running `reman workers update` and `reman workers install`",
                        WorkerLock::FILE_NAME
                    );
                    WorkersCommand::Update {
                        names: Vec::new(),
                        catalogs: Vec::new(),
                    }
                    .run(&root)?;
                    WorkersCommand::Install.run(&root)?;
                }

                let reman = Self::open(&root)?;
                let options = InitOptions {
                    date: Self::utc_date(),
                    catalogs: WorkerLock::read(&root)?.catalogs,
                    kinds,
                    dev,
                };
                let outcome = Initializer::run(&reman, &options)?;

                print!("{}", outcome.report);
                outcome.edits.save(dry_run)?;

                Ok(ExitCode::SUCCESS)
            }
            command => {
                let root = Repository::find_root(&self.root)?;

                command.run(&Self::open(&root)?.load()?)
            }
        }
    }

    fn open(root: &Path) -> Result<Reman> {
        let lock = WorkerLock::read(root)?;

        lock.check_catalogs(&Self::read_catalogs(root)?)?;

        Reman::new(WorkerManager::open(
            root,
            &WorkerStore::find()?,
            &lock,
            std::env::vars_os().collect(),
        )?)
    }

    fn read_catalogs(root: &Path) -> Result<BTreeMap<String, String>> {
        let path = root.join(config::FILE_NAME);
        let catalogs = if path.exists() {
            config::File::read(&path)?.catalogs
        } else {
            BTreeMap::new()
        };

        if catalogs.is_empty() {
            let (name, url) = Self::DEFAULT_CATALOG;

            return Ok(BTreeMap::from([(name.to_owned(), url.to_owned())]));
        }

        Ok(catalogs)
    }

    /// The repository root, else the nearest folder with a `reman.lock`, else `start`.
    fn find_worker_root(start: &Path) -> Result<PathBuf> {
        if let Ok(root) = Repository::find_root(start) {
            return Ok(root);
        }

        let start = std::env::current_dir()?.join(start).normalize();

        Ok(start
            .ancestors()
            .find(|folder| folder.join(WorkerLock::FILE_NAME).is_file())
            .unwrap_or(&start)
            .to_path_buf())
    }

    /// Workers that aren't locked yet must not receive reman's token variables.
    fn create_worker_environment() -> Vec<(OsString, OsString)> {
        let token_variables = WorkerManager::KNOWN_TOKEN_VARIABLES
            .map(str::to_owned)
            .into_iter()
            .collect();

        WorkerManager::remove_tokens(std::env::vars_os().collect(), &token_variables)
    }

    fn utc_date() -> Date {
        jiff::Timestamp::now().to_zoned(TimeZone::UTC).date()
    }
}

impl WorkersCommand {
    fn run(self, root: &Path) -> Result<()> {
        let store = WorkerStore::find()?;

        match self {
            WorkersCommand::Install => {
                let lock = WorkerLock::read(root)?;

                lock.check_catalogs(&Cli::read_catalogs(root)?)?;

                for line in store.install(&lock, root, &Cli::create_worker_environment())? {
                    println!("{line}");
                }
            }
            WorkersCommand::Update {
                names,
                catalogs: catalog_overrides,
            } => {
                let catalogs = Cli::read_catalogs(root)?;
                let mut fetch_urls = catalogs.clone();

                for catalog_override in &catalog_overrides {
                    let Some((name, url)) = catalog_override.split_once('=') else {
                        bail!("`--catalog {catalog_override}` is not NAME=URL");
                    };
                    let Some(fetch_url) = fetch_urls.get_mut(name) else {
                        bail!("`--catalog {catalog_override}`: [catalogs] has no catalog `{name}`");
                    };

                    *fetch_url = if url.contains("://") {
                        url.to_owned()
                    } else {
                        FileUrl::from_path(Path::new(url))?
                    };
                }

                let previous = WorkerLock::read_optional(root)?;
                let update = WorkerUpdate::choose(
                    &catalogs,
                    &WorkerUpdate::fetch(&fetch_urls)?,
                    &previous,
                    &names,
                )?;

                for line in &update.report {
                    println!("{line}");
                }

                if update.lock != previous {
                    update.lock.write(root)?;
                    println!("wrote {}", WorkerLock::FILE_NAME);
                }
            }
            WorkersCommand::Catalog {
                version,
                url,
                target,
                output,
                merges,
                binaries,
            } => {
                let target = target.unwrap_or_else(WorkerStore::host_target);
                let mut folder = CatalogFolder::open(&output)?;

                for merge in &merges {
                    for line in folder.merge(merge)? {
                        println!("{line}");
                    }
                }

                let url = match url {
                    Some(url) => url,
                    None => format!("{}/", FileUrl::from_path(&output)?),
                };
                let environment = Cli::create_worker_environment();

                for binary in &binaries {
                    println!(
                        "{}",
                        folder.add(binary, &version, &target, &url, &environment)?
                    );
                }
            }
            WorkersCommand::List => {
                let lock = WorkerLock::read(root)?;
                let worker_rows = store
                    .list(&lock)
                    .into_iter()
                    .map(|status| {
                        [
                            status.name,
                            status.version,
                            status.kinds.join(", "),
                            status.state.to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                let width = |column: usize| {
                    worker_rows
                        .iter()
                        .map(|row| row[column].len())
                        .max()
                        .unwrap_or(0)
                };
                let (name_width, version_width, kinds_width) = (width(0), width(1), width(2));

                println!("workers of {} for {}", root.display(), store.target());

                for [name, version, kinds, state] in &worker_rows {
                    println!(
                        "{name:name_width$}  {version:version_width$}  {kinds:kinds_width$}  {state}"
                    );
                }
            }
        }

        Ok(())
    }
}

impl Command {
    fn run(self, repository: &Repository) -> Result<ExitCode> {
        match self {
            Command::Init { .. } | Command::Workers(_) => {
                unreachable!("`init` and `workers` run without a loaded repository")
            }
            Command::Show { project } => {
                let node = repository.resolve(&project)?;

                print!("{}", ProjectView { repository, node });
            }
            Command::Graph { all, dot } => {
                let format = if dot {
                    GraphFormat::Dot
                } else {
                    GraphFormat::Text
                };

                print!(
                    "{}",
                    GraphView {
                        repository,
                        all,
                        format
                    }
                );
            }
            Command::Impact { since } => {
                for node in Diff::from_revision(repository, since.as_deref())?.impact(repository) {
                    println!("{}", repository.nodes[node].id);
                }
            }
            Command::Change {
                projects,
                message,
                dry_run,
            } => {
                repository
                    .changes()
                    .create(&projects, &message)?
                    .save(dry_run)?;
            }
            Command::Check { base, since } => {
                if since.is_some() {
                    eprintln!(
                        "warning: `reman check --since` is deprecated and will be removed in reman 2.0: use `--base`"
                    );
                }

                let report = Check::run(repository, base.or(since).as_deref())?;

                Self::print_report(&report);

                if !report.errors.is_empty() {
                    return Ok(ExitCode::FAILURE);
                }

                println!("ok");
            }
            Command::Plan => print!(
                "{}",
                Plan::from_change_files(repository)?.describe(repository)
            ),
            Command::Release(ReleaseCommand::Prepare {
                dry_run,
                date,
                no_check,
            }) => {
                if !no_check {
                    let report = Check::run_before_prepare(repository)?;

                    if !report.errors.is_empty() {
                        Self::print_report(&Report {
                            notes: Vec::new(),
                            ..report
                        });
                        bail!("`reman check` fails (`--no-check` to prepare anyway)");
                    }
                }

                let preparation = Preparation::new(repository, date.unwrap_or_else(Cli::utc_date))?;

                print!("{}", preparation.plan.describe(repository));
                preparation.save(dry_run)?;
            }
            Command::Release(ReleaseCommand::Publish {
                dry_run,
                draft,
                offline,
                env_file,
                packages,
                registries,
                host,
            }) => {
                let variables = match &env_file {
                    Some(path) => {
                        VariableSet::read(&repository.open_checkout()?, &repository.root, path)?
                    }
                    None => VariableSet::default(),
                };
                let options = PublishOptions {
                    dry_run,
                    draft,
                    offline,
                    variables,
                    packages,
                    selection: (!registries.is_empty() || host)
                        .then_some(PublishSelection { registries, host }),
                };
                let publications =
                    Publisher::new(repository, &options)?.publish(&mut std::io::stderr())?;

                println!("{}", serde_json::to_string_pretty(&publications)?);
            }
            Command::Install(options) => {
                options.run(repository, Mode::Run, &[tasks::INSTALL.to_owned()])?
            }
            Command::Lint(options) => {
                options.run(repository, Mode::Run, &[tasks::LINT.to_owned()])?
            }
            Command::Format(options) => {
                options.run(repository, Mode::Fix, &[tasks::LINT.to_owned()])?
            }
            Command::Test { suites, options } => {
                let suites = if suites.is_empty() {
                    tasks::TESTS.map(str::to_owned).to_vec()
                } else {
                    suites
                };

                options.run(repository, Mode::Run, &suites)?;
            }
            Command::Generate(options) => {
                options.run(repository, Mode::Run, &tasks::GENERATE.map(str::to_owned))?;
            }
            Command::Run { suites, options } => options.run(repository, Mode::Run, &suites)?,
            Command::Dependencies(command) => return Self::run_dependencies(repository, command),
        }

        Ok(ExitCode::SUCCESS)
    }

    fn run_dependencies(repository: &Repository, command: DependenciesCommand) -> Result<ExitCode> {
        match command {
            DependenciesCommand::Check => {
                let versions = DependencyVersionSet::read(repository)?;

                for drift in versions.drifts() {
                    println!(
                        "error: the {} lock files have {} at {}",
                        drift.language.name(),
                        drift.name,
                        drift.describe_versions()
                    );
                }

                if !versions.drifts().is_empty() {
                    println!(
                        "`reman dependencies update` moves every lock file to the newest of them"
                    );

                    return Ok(ExitCode::FAILURE);
                }

                println!("ok");
            }
            DependenciesCommand::Update { names, dry_run } => {
                let root = repository.root.clone();
                let mut execute = |update: &LockUpdate| -> Result<bool> {
                    let command = &update.command;
                    let arguments = command
                        .arguments
                        .iter()
                        .map(|argument| match argument {
                            Argument::Text(text) => Ok(text.as_str()),
                            Argument::Variable(name) => {
                                bail!("`{}` reads {name}, which an update can't", command.format())
                            }
                        })
                        .collect::<Result<Vec<_>>>()?;

                    Ok(std::process::Command::new(&command.program)
                        .args(arguments)
                        .envs(command.environment.iter().cloned())
                        .current_dir(root.join(&command.folder))
                        .status()?
                        .success())
                };
                let mut report = |update: &LockUpdate| {
                    println!(
                        "{}: {}",
                        update.command.describe_folder(),
                        update.command.format()
                    );
                };

                DependencyUpdate::new(repository, names)
                    .run(if dry_run { None } else { Some(&mut execute) }, &mut report)?;

                let drifts = DependencyVersionSet::read(repository)?;

                if !dry_run && !drifts.drifts().is_empty() {
                    for drift in drifts.drifts() {
                        println!(
                            "error: {} stays at {}",
                            drift.name,
                            drift.describe_versions()
                        );
                    }

                    return Ok(ExitCode::FAILURE);
                }
            }
        }

        Ok(ExitCode::SUCCESS)
    }

    fn print_report(report: &Report) {
        for note in &report.notes {
            println!("note: {note}");
        }

        for error in &report.errors {
            println!("error: {error}");
        }
    }
}

impl TaskOptions {
    fn run(&self, repository: &Repository, mode: Mode, suites: &[String]) -> Result<()> {
        let coverage = match &self.since {
            Some(since) => Some(Diff::from_revision(repository, Some(since))?.impact(repository)),
            None => None,
        };
        let languages = self
            .languages
            .iter()
            .map(|name| repository.reman.languages().find(name))
            .collect::<Result<Vec<_>>>()?;
        let selection = Selection {
            mode,
            suites,
            tasks: &self.tasks,
            languages: &languages,
            coverage: coverage.as_ref(),
        };
        let steps = selection.steps(repository)?;

        if steps.is_empty() {
            println!("nothing to run");

            return Ok(());
        }

        let options = RunOptions {
            dry_run: self.dry_run,
            fail_fast: !self.no_fail_fast,
        };

        options.run(&repository.root, &steps)
    }
}
