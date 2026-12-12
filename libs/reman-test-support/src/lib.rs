mod server;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use reman_core::config::Kind;
use reman_core::init::{InitOptions, KindPattern};
use reman_core::release::Preparation;
use reman_core::release::plan::Plan;
use reman_core::repository::Repository;
use reman_core::tasks::{Mode, Selection, Step};
use reman_core::{Reman, RemanBuilder};
use reman_es_core::{PathExt, Scope};
use reman_host_core::MemoryHost;
use reman_vcs_core::MemoryVcs;
pub use server::FileServer;
use tempfile::TempDir;

pub struct Fixture {
    pub dir: TempDir,
    pub vcs: MemoryVcs,
    pub host: MemoryHost,
    add_ecosystems: fn(RemanBuilder) -> RemanBuilder,
}

impl Fixture {
    pub const ROOT_FILE: &str = r#"
[repository]
memory = "owner/name"
tag = "{name}/v{version}"
changes = ".changes"

[repository.project]
skip = ["tests/**"]
"#;

    pub fn new() -> Self {
        Self::with_ecosystems(|builder| builder)
    }

    pub fn with_ecosystems(add_ecosystems: fn(RemanBuilder) -> RemanBuilder) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fixture = Fixture {
            vcs: MemoryVcs::new(dir.path()),
            host: MemoryHost::default(),
            dir,
            add_ecosystems,
        };

        fixture.write_file("reman.toml", Self::ROOT_FILE);

        fixture
    }

    pub fn create_diamond() -> Self {
        let fixture = Fixture::new();

        fixture.write_diamond();

        fixture
    }

    pub fn write_diamond(&self) -> &Self {
        self.write_cargo_workspace("rs")
            .write_crate("rs", "core", &[], Some("library"))
            .write_crate("rs", "left", &["core"], Some("library"))
            .write_crate("rs", "right", &["core"], Some("library"))
            .write_crate("rs", "app", &["left", "right"], Some("app"))
            .write_release_record()
            .commit()
    }

    pub fn builder(&self) -> RemanBuilder {
        let builder = Reman::builder()
            .ecosystem(reman_es_rust::Rust)
            .package_manager(reman_pm_cargo::Cargo)
            .ecosystem(reman_es_typescript::Typescript)
            .package_manager(reman_pm_pnpm::Pnpm)
            .package_manager(reman_pm_npm::Npm)
            .ecosystem(reman_es_dotnet::Dotnet)
            .package_manager(reman_pm_dotnet::DotnetCli);

        (self.add_ecosystems)(builder)
            .version_control(self.vcs.clone())
            .host(self.host.clone())
    }

    pub fn reman(&self) -> Reman {
        self.builder().build().unwrap()
    }

    pub fn repository(&self) -> Repository {
        self.reman().load(self.root()).unwrap()
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn write_file(&self, path: &str, text: &str) -> &Self {
        let absolute = self.root().join(path);

        std::fs::create_dir_all(absolute.parent().unwrap()).unwrap();
        std::fs::write(absolute, text.trim_start()).unwrap();

        self
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root().join(path)).unwrap()
    }

    pub fn exists(&self, path: &str) -> bool {
        self.root().join(path).exists()
    }

    pub fn commit(&self) -> &Self {
        self.vcs.commit().unwrap();

        self
    }

    pub fn tag(&self, name: &str) -> &Self {
        self.vcs.tag(name).unwrap();

        self
    }

    /// The root file with `versioning = "pull-request"`.
    pub fn write_pull_request_root_file(&self) -> &Self {
        self.write_file(
            "reman.toml",
            &Self::ROOT_FILE.replace(
                "changes = \".changes\"\n",
                "changes = \".changes\"\nversioning = \"pull-request\"\n",
            ),
        )
    }

    pub fn head(&self) -> String {
        self.repository().open_checkout().unwrap().head().unwrap()
    }

    pub fn write_cargo_workspace(&self, path: &str) -> &Self {
        self.write_file(
            &format!("{path}/Cargo.toml"),
            "[workspace]\nmembers = [\"*\"]\n\n[workspace.package]\nversion = \"0.1.0\"\n",
        );

        self.write_file(
            &format!("{path}/reman.toml"),
            "[workspace]\nlanguage = \"rust\"\n",
        )
    }

    pub fn write_crate(
        &self,
        workspace: &str,
        name: &str,
        dependencies: &[&str],
        kind: Option<&str>,
    ) -> &Self {
        let dependencies = dependencies
            .iter()
            .map(|dependency| format!("{dependency} = {{ path = \"../{dependency}\" }}\n"))
            .collect::<String>();

        self.write_file(
            &format!("{workspace}/{name}/Cargo.toml"),
            &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n{dependencies}"),
        );
        self.write_file(&format!("{workspace}/{name}/src/lib.rs"), "");

        if let Some(kind) = kind {
            self.write_file(
                &format!("{workspace}/{name}/reman.toml"),
                &format!("[project]\nkind = \"{kind}\"\n"),
            )
            .write_file(
                &format!("{workspace}/{name}/CHANGELOG.md"),
                &format!("# {name}\n"),
            );
        }

        self
    }

    pub fn write_release_record(&self) -> &Self {
        let repository = self.repository();
        let versions = repository
            .projects()
            .map(|(_, node)| {
                format!(
                    "\"{}\" = \"{}\"\n",
                    node.id,
                    node.package.version.clone().unwrap_or_default()
                )
            })
            .collect::<String>();

        self.write_file(
            ".changes/release.toml",
            &format!("date = \"2026-01-01\"\n\n[versions]\n{versions}"),
        )
    }

    pub fn write_change_file(&self, name: &str, levels: &[(&str, &str)], note: &str) -> &Self {
        let header = levels
            .iter()
            .map(|(project, level)| format!("{project}: {level}\n"))
            .collect::<String>();

        self.write_file(
            &format!(".changes/pending/{name}.md"),
            &format!("---\n{header}---\n\n{note}\n"),
        )
    }

    pub fn prepare(repository: &Repository) -> anyhow::Result<Preparation> {
        Preparation::new(repository, jiff::civil::date(2026, 2, 2))
    }

    pub fn create_plan(repository: &Repository) -> Plan {
        Self::prepare(repository).unwrap().plan
    }

    pub fn apply(repository: &Repository) {
        Self::prepare(repository).unwrap().edits.apply().unwrap();
    }

    pub fn format_versions(repository: &Repository, plan: &Plan) -> Vec<String> {
        plan.releases
            .iter()
            .map(|release| {
                format!(
                    "{} {} -> {}",
                    repository.nodes[release.node].id, release.previous, release.version
                )
            })
            .collect()
    }

    pub fn format_edges(repository: &Repository, scope: Scope) -> Vec<String> {
        repository
            .edges
            .iter()
            .filter(|edge| edge.scope == scope)
            .map(|edge| {
                format!(
                    "{} -> {}",
                    repository.nodes[edge.from].id, repository.nodes[edge.to].id
                )
            })
            .collect()
    }

    /// Also selects dependents of the packages named by `changes`.
    pub fn select_commands(
        repository: &Repository,
        mode: Mode,
        suites: &[&str],
        changes: Option<&[&str]>,
    ) -> Vec<String> {
        let changes: Option<BTreeSet<usize>> = changes.map(|names| {
            let nodes = names.iter().map(|name| repository.resolve(name).unwrap());

            repository.collect_dependent_closure(nodes, &[Scope::Normal, Scope::Dev])
        });
        let suites = suites
            .iter()
            .map(|suite| (*suite).to_owned())
            .collect::<Vec<_>>();
        let selection = Selection {
            mode,
            suites: &suites,
            tasks: &[],
            languages: &[],
            coverage: changes.as_ref(),
        };

        selection
            .steps(repository)
            .unwrap()
            .into_iter()
            .map(|step| format!("{}: {}", step.cwd.to_slash(), step.command))
            .collect()
    }

    pub fn create_step(label: &str, command: &str) -> Step {
        Step {
            label: label.to_owned(),
            command: command.to_owned(),
            cwd: PathBuf::new(),
            env: IndexMap::new(),
        }
    }

    pub fn create_init_options(dev: &[&str], kinds: &[(Kind, &str)]) -> InitOptions {
        let kind_pattern = |(kind, pattern): &(Kind, &str)| KindPattern {
            kind: *kind,
            pattern: (*pattern).to_owned(),
        };

        InitOptions {
            date: jiff::civil::date(2026, 1, 1),
            kinds: kinds.iter().map(kind_pattern).collect(),
            dev: dev.iter().map(|pattern| (*pattern).to_owned()).collect(),
        }
    }
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}
