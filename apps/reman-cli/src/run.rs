use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Result, bail};
use clap::Parser;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use reman_core::check::{Check, Report};
use reman_core::dependencies::{DependencyUpdate, DependencyVersionTable, LockUpdate};
use reman_core::diff::Diff;
use reman_core::init::{InitOptions, Initializer};
use reman_core::release::plan::Plan;
use reman_core::release::{Preparation, PublishOptions, Publisher, VariableTable};
use reman_core::repository::Repository;
use reman_core::show::{GraphFormat, GraphView, ProjectView};
use reman_core::tasks::{self, Mode, RunOptions, Selection};
use reman_core::{Reman, RemanBuilder};
use reman_es_core::PathExt;

#[cfg(feature = "workers")]
use super::PluginsCommand;
use super::{Cli, Command, DependenciesCommand, ReleaseCommand, TaskOptions};

impl Cli {
    pub fn builder() -> RemanBuilder {
        let builder = Reman::builder();
        #[cfg(feature = "rust")]
        let builder = builder
            .ecosystem(reman_es_rust::Rust)
            .package_manager(reman_pm_cargo::Cargo);
        #[cfg(feature = "typescript")]
        let builder = builder
            .ecosystem(reman_es_typescript::Typescript)
            .package_manager(reman_pm_pnpm::Pnpm)
            .package_manager(reman_pm_npm::Npm);
        #[cfg(feature = "dotnet")]
        let builder = builder
            .ecosystem(reman_es_dotnet::Dotnet)
            .package_manager(reman_pm_dotnet::DotnetCli);
        #[cfg(feature = "git")]
        let builder = builder.version_control(reman_vcs_git::Git);
        #[cfg(feature = "github")]
        let builder = builder.host(reman_host_github::GitHub);
        #[cfg(feature = "workers")]
        let builder = builder.plugin_loader(reman_worker_client::WorkerLoader::new());

        builder
    }

    pub fn execute(builder: RemanBuilder) -> ExitCode {
        let result = builder.build().and_then(|reman| Cli::parse().run(&reman));

        match result {
            Ok(code) => code,
            Err(error) => {
                eprintln!("error: {error:#}");

                ExitCode::FAILURE
            }
        }
    }

    fn run(self, reman: &Reman) -> Result<ExitCode> {
        if let Command::Init {
            kinds,
            dev,
            dry_run,
        } = self.command
        {
            let options = InitOptions {
                date: Self::utc_date(),
                kinds,
                dev,
            };
            let root = Self::find_repository_root(reman, &self.root)?;
            let outcome = Initializer::run(reman, &root, &options)?;

            print!("{}", outcome.report);
            outcome.edits.save(dry_run)?;

            return Ok(ExitCode::SUCCESS);
        }

        #[cfg(feature = "workers")]
        if let Command::Plugins(command) = self.command {
            return command.run(&Repository::find_root(&self.root)?);
        }

        self.command.run(&reman.find(&self.root)?)
    }

    fn utc_date() -> Date {
        jiff::Timestamp::now().to_zoned(TimeZone::UTC).date()
    }

    fn find_repository_root(reman: &Reman, start: &Path) -> Result<PathBuf> {
        match reman.find(start) {
            Ok(repository) => Ok(repository.root),
            Err(_) => reman.open(start)?.workdir(),
        }
    }
}

impl Command {
    fn run(self, repository: &Repository) -> Result<ExitCode> {
        match self {
            Command::Init { .. } => unreachable!("`init` runs without a repository"),
            #[cfg(feature = "workers")]
            Command::Plugins(_) => unreachable!("`plugins` runs without loading the repository"),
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
            Command::Check { base } => {
                let report = Check::run(repository, base.as_deref())?;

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
            }) => {
                let variables = match &env_file {
                    Some(path) => VariableTable::read(
                        repository.open_checkout()?.as_ref(),
                        &repository.root,
                        path,
                    )?,
                    None => VariableTable::default(),
                };
                let options = PublishOptions {
                    dry_run,
                    draft,
                    offline,
                    variables,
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
            Command::Test { suites, args } => {
                let suites = if suites.is_empty() {
                    tasks::TESTS.map(str::to_owned).to_vec()
                } else {
                    suites
                };

                args.run(repository, Mode::Run, &suites)?;
            }
            Command::Generate(options) => {
                options.run(repository, Mode::Run, &tasks::GENERATE.map(str::to_owned))?;
            }
            Command::Run { suites, args } => args.run(repository, Mode::Run, &suites)?,
            Command::Dependencies(command) => return Self::run_dependencies(repository, command),
        }

        Ok(ExitCode::SUCCESS)
    }

    fn run_dependencies(repository: &Repository, command: DependenciesCommand) -> Result<ExitCode> {
        match command {
            DependenciesCommand::Check => {
                let versions = DependencyVersionTable::read(repository)?;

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
                    Ok(std::process::Command::new(&update.arguments[0])
                        .args(&update.arguments[1..])
                        .current_dir(root.join(&update.workspace))
                        .status()?
                        .success())
                };
                let mut report = |update: &LockUpdate| {
                    println!(
                        "{}: {}",
                        update.workspace.to_slash(),
                        update.arguments.join(" ")
                    );
                };

                DependencyUpdate::new(repository, names)
                    .run(if dry_run { None } else { Some(&mut execute) }, &mut report)?;

                let drifts = DependencyVersionTable::read(repository)?;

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

#[cfg(feature = "workers")]
impl PluginsCommand {
    fn run(self, root: &Path) -> Result<ExitCode> {
        use reman_worker_client::{PluginCache, PluginStore};

        let plugins =
            reman_core::config::File::read(&root.join(reman_core::config::FILE_NAME))?.plugins;
        let store = PluginStore::new(PluginCache::find()?);

        match self {
            PluginsCommand::Install => {
                for line in store.install(root, &plugins)? {
                    println!("{line}");
                }
            }
            PluginsCommand::Update { names, dry_run } => {
                let (edits, report) = store.update(root, &plugins, &names)?;

                for line in report {
                    println!("{line}");
                }

                edits.save(dry_run)?;
            }
            PluginsCommand::List => {
                let statuses = store.list(root, &plugins)?;
                let rows = statuses
                    .iter()
                    .map(|status| {
                        [
                            status.name.clone(),
                            status.version.clone().unwrap_or_else(|| "-".to_owned()),
                            status.source.clone(),
                            status.state.to_string(),
                        ]
                    })
                    .collect::<Vec<_>>();
                let width =
                    |column: usize| rows.iter().map(|row| row[column].len()).max().unwrap_or(0);
                let (name_width, version_width, source_width) = (width(0), width(1), width(2));

                println!("{} plugins of {}", store.target(), root.display());

                for [plugin, plugin_version, plugin_source, state] in &rows {
                    println!(
                        "{plugin:name_width$}  {plugin_version:version_width$}  {plugin_source:source_width$}  {state}"
                    );
                }
            }
        }

        Ok(ExitCode::SUCCESS)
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
