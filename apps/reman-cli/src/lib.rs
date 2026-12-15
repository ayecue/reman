mod run;

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use jiff::civil::Date;
use reman_core::init::KindPattern;

/// Repository's release manager: projects, versions, change files, changelogs, releases, lints and tests.
#[derive(Parser)]
#[command(name = "reman", version)]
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
        #[arg(long)]
        base: Option<String>,
        /// Deprecated: use `--base`; this option will be removed in reman 2.0.
        #[arg(long, value_name = "BASE", conflicts_with = "base")]
        since: Option<String>,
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
        options: TaskOptions,
    },
    /// Executes the `generate` and `build` suites: rewrites generated files, then rebuilds what reads them.
    Generate(TaskOptions),
    /// Registry packages the lock files of one language resolve to different semver-compatible versions.
    #[command(subcommand)]
    Dependencies(DependenciesCommand),
    /// The workers `reman.lock` pins: `update` locks the newest of the catalogs, `install` downloads them.
    #[command(subcommand)]
    Workers(WorkersCommand),
    /// Executes tasks from arbitrary suites.
    Run {
        #[arg(required = true)]
        suites: Vec<String>,
        #[command(flatten)]
        options: TaskOptions,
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

#[derive(Subcommand)]
pub enum WorkersCommand {
    /// Downloads the locked workers for this platform into the store, checking their SHA-256.
    Install,
    /// Reads the catalogs of [catalogs] and locks the newest version of each worker this reman supports.
    Update {
        /// The workers to update (default: every worker).
        names: Vec<String>,
        /// Reads the catalog NAME of [catalogs] from URL, or from a file path, instead; the lock still names the URL
        /// of [catalogs].
        #[arg(long = "catalog", value_name = "NAME=URL")]
        catalogs: Vec<String>,
    },
    /// Copies worker binaries into a folder as `<name>-<target>` and lists them in its reman-catalog.json, as a
    /// release publishes them; each binary runs once to describe what it serves, so it runs on this machine.
    Catalog {
        /// The version of the workers.
        #[arg(long)]
        version: String,
        /// The URL of the folder, which the catalog prefixes to each file name (default: the folder's file:// URL).
        #[arg(long)]
        url: Option<String>,
        /// The target triple of the binaries (default: this machine's).
        #[arg(long)]
        target: Option<String>,
        /// The folder; a catalog in it gains the binaries.
        #[arg(long)]
        output: PathBuf,
        /// Adds the catalog of this folder and its binaries, such as another target's (repeatable).
        #[arg(long = "merge", value_name = "FOLDER")]
        merges: Vec<PathBuf>,
        binaries: Vec<PathBuf>,
    },
    /// Each locked worker's version, kinds, and whether it is installed.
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
        /// Uploads a released package from its file in this folder (as packing names it) instead of packing it;
        /// a file that no released package names is an error.
        #[arg(long)]
        packages: Option<PathBuf>,
        /// Uploads only to this registry (repeatable), such as `crates.io`; the host's tags, releases and assets then
        /// wait for `--host`.
        #[arg(long = "registry")]
        registries: Vec<String>,
        /// Creates the host's tags, releases and assets; with `--registry`, after those uploads, and alone, without
        /// uploading.
        #[arg(long)]
        host: bool,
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
