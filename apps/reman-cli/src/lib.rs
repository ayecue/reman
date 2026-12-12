mod run;

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use jiff::civil::Date;
use reman_core::init::KindPattern;

/// Repository's release manager: projects, versions, change files, changelogs, releases, lints and tests.
#[derive(Parser)]
#[command(name = "reman")]
pub struct Cli {
    /// Folder inside the repository (default: the current one).
    #[arg(long, global = true, default_value = ".")]
    pub root: PathBuf,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Creates missing reman.toml files from reviewable guesses and initializes the release record.
    Init {
        /// `KIND=PATTERN`: assigns a kind to packages selected by ID, name, or folder glob
        /// (repeatable; earliest match wins).
        #[arg(long = "kind")]
        kinds: Vec<KindPattern>,
        /// Marks packages and workspace folders as development-only without [project] (repeatable).
        #[arg(long)]
        dev: Vec<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Package's settings, with the file each came from, and its dependencies.
    Show { project: String },
    /// Projects and what they depend on (`--all`: every package and test dependency).
    Graph {
        #[arg(long)]
        all: bool,
        #[arg(long)]
        dot: bool,
    },
    /// Lists packages modified since a commit (default: previous release) and their dependents.
    Impact {
        #[arg(long)]
        since: Option<String>,
    },
    /// Creates a change file, for example: `reman change rs/reman-core:minor reman-cli:patch -m "<message>"`.
    Change {
        /// `project:level`, where level is major, minor, patch, or none.
        #[arg(required = true)]
        projects: Vec<String>,
        #[arg(short, long)]
        message: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Files agree with each other, and every project changed since the last release is named by a change file.
    Check {
        /// The branch a pull request merges into, such as `origin/main`: the changes since it need change files, and
        /// in pull-request versioning the branch contains it and has the versions its changes produce.
        #[arg(long, alias = "since")]
        base: Option<String>,
    },
    /// Preview the next release.
    Plan,
    #[command(subcommand)]
    Release(ReleaseCommand),
    /// Runs the `install` suite for all workspace dependencies.
    Install(TaskOptions),
    /// Executes the `lint` suite.
    Lint(TaskOptions),
    /// Applies lint fixes.
    Format(TaskOptions),
    /// Executes the `unit` and `integration` suites or explicitly selected suites such as `e2e`.
    Test {
        suites: Vec<String>,
        #[command(flatten)]
        args: TaskOptions,
    },
    /// Executes the `generate` and `build` suites: rewrites generated files, then rebuilds what reads them.
    Generate(TaskOptions),
    /// Registry packages the lock files of one language resolve to different semver-compatible versions.
    #[command(subcommand)]
    Dependencies(DependenciesCommand),
    /// Released worker binaries of the `source` plugins: `reman.lock` and the user's cache.
    #[cfg(feature = "workers")]
    #[command(subcommand)]
    Plugins(PluginsCommand),
    /// Executes tasks from arbitrary suites.
    Run {
        #[arg(required = true)]
        suites: Vec<String>,
        #[command(flatten)]
        args: TaskOptions,
    },
}

#[derive(Subcommand)]
pub enum DependenciesCommand {
    /// Fails when a registry package has several semver-compatible versions across lock files.
    Check,
    /// Moves every lock file to the newest compatible version another lock file has.
    Update {
        /// The packages to move (default: every package with several versions).
        names: Vec<String>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[cfg(feature = "workers")]
#[derive(Subcommand)]
pub enum PluginsCommand {
    /// Downloads the binary `reman.lock` pins for this platform into the cache, checking its SHA-256.
    Install,
    /// Reads the manifest of each `source` (default: every plugin) and pins its release in `reman.lock`.
    Update {
        /// The plugins to update (default: every `source` plugin).
        names: Vec<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Each plugin's version, source, and whether this platform's binary is cached.
    List,
}

#[derive(Subcommand)]
pub enum ReleaseCommand {
    /// Updates versions, changelogs, and the release record, then consumes change files.
    Prepare {
        #[arg(long)]
        dry_run: bool,
        /// Date of the changelog sections (default: today, UTC).
        #[arg(long)]
        date: Option<Date>,
        /// Prepares the release despite `reman check` failures.
        #[arg(long)]
        no_check: bool,
    },
    /// Uploads the released packages a registry lacks (`[languages.<name>] publish`), then creates missing version
    /// tags and GitHub releases for released apps, printing release JSON.
    Publish {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        draft: bool,
        /// Read tags only from the local repository, not GitHub.
        #[arg(long)]
        offline: bool,
        /// Reads the tokens from this file (such as `.env`), which git must not track; a dry run then checks them.
        #[arg(long)]
        env_file: Option<PathBuf>,
    },
}

#[derive(Args)]
pub struct TaskOptions {
    /// Select tasks by key (repeatable).
    #[arg(long = "task")]
    pub tasks: Vec<String>,
    /// Select tasks by language (repeatable).
    #[arg(long = "language")]
    pub languages: Vec<String>,
    /// Select tasks covering packages changed since a commit (`--since` alone: last release) and their dependents.
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    pub since: Option<String>,
    /// Displays commands without executing them.
    #[arg(long)]
    pub dry_run: bool,
    /// Executes all tasks and reports failure after completion.
    #[arg(long)]
    pub no_fail_fast: bool,
}
