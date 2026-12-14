mod file_server;
mod upload_script;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use file_server::{FileServer, ServerRequest, ServerResponse};
use indexmap::IndexMap;
use reman_core::Reman;
use reman_core::config::Kind;
use reman_core::init::{InitOptions, KindPattern};
use reman_core::release::Preparation;
use reman_core::release::plan::Plan;
use reman_core::repository::Repository;
use reman_core::tasks::{Mode, Selection, Step};
use reman_dotnet::DotnetWorker;
use reman_es_core::{PathExt, Scope};
use reman_host_core::MemoryHost;
use reman_http::{AuthorizedClient, HttpClient, HttpRequest, HttpResponse};
use reman_rust::RustWorker;
use reman_typescript::TypescriptWorker;
use reman_vcs_core::MemoryVcs;
use reman_worker::{PanicPolicy, Worker};
use reman_worker_manager::{InProcessWorker, WorkerManager};
use tempfile::TempDir;
pub use upload_script::UploadScript;

pub struct RepositoryFixture {
    pub dir: TempDir,
    pub vcs: MemoryVcs,
    pub host: MemoryHost,
    workers: Vec<(String, Worker)>,
}

impl RepositoryFixture {
    pub const REMOTE_URL: &str = "memory://owner/name";
    pub const ROOT_FILE: &str = r#"
[repository]
vcs = "memory"
host = "memory"
tag = "{name}/v{version}"
changes = ".changes"

[repository.project]
skip = ["tests/**"]
"#;

    pub fn new() -> Self {
        Self::with_workers(Vec::new())
    }

    pub fn with_workers(workers: Vec<(&str, Worker)>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fixture = RepositoryFixture {
            vcs: MemoryVcs::new(dir.path()),
            host: MemoryHost::default(),
            dir,
            workers: workers
                .into_iter()
                .map(|(name, worker)| (name.to_owned(), worker))
                .collect(),
        };

        fixture.vcs.set_remote_url(Self::REMOTE_URL);
        fixture.write_file("reman.toml", Self::ROOT_FILE);

        fixture
    }

    pub fn create_diamond() -> Self {
        let fixture = RepositoryFixture::new();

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

    pub fn create_workers(&self) -> Vec<(String, InProcessWorker)> {
        let workers = [
            ("reman-rust", RustWorker::create()),
            ("reman-typescript", TypescriptWorker::create()),
            ("reman-dotnet", DotnetWorker::create()),
            (
                "memory-vcs",
                Worker::new().version_control(self.vcs.clone()),
            ),
            ("memory-host", Worker::new().host(self.host.clone())),
        ];

        workers
            .into_iter()
            .map(|(name, worker)| (name.to_owned(), worker))
            .chain(self.workers.iter().cloned())
            .map(|(name, worker)| (name, Self::serve_in_process(worker)))
            .collect()
    }

    pub fn serve_in_process(worker: Worker) -> InProcessWorker {
        Arc::new(move |reader, writer| {
            // `Process::in_process` reports an in-process worker's end without an exit status.
            let _ = worker
                .clone()
                .panic_policy(PanicPolicy::Continue)
                .serve_stream(reader, writer);
        })
    }

    /// Each run needs a new response cache because the repository changes between runs.
    pub fn reman(&self) -> Reman {
        Reman::new(WorkerManager::in_process(
            self.root(),
            self.create_workers(),
        ))
        .unwrap()
    }

    pub fn repository(&self) -> Repository {
        self.reman().load().unwrap()
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn write_file(&self, path: &str, text: &str) -> &Self {
        let destination = self.root().join(path);

        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::write(destination, text.trim_start()).unwrap();

        self
    }

    pub fn read_file(&self, path: &str) -> String {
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

    pub fn create_package(name: &str, path: &str) -> reman_es_core::Package {
        reman_es_core::Package {
            name: name.to_owned(),
            path: path.into(),
            version: Some("1.0.0".to_owned()),
            version_group: None,
            dependencies: Vec::new(),
            references: Vec::new(),
            is_private: false,
            binary: false,
            library: true,
        }
    }

    pub fn create_init_options(dev: &[&str], kinds: &[(Kind, &str)]) -> InitOptions {
        let kind_pattern = |(kind, pattern): &(Kind, &str)| KindPattern {
            kind: *kind,
            pattern: (*pattern).to_owned(),
        };

        InitOptions {
            date: jiff::civil::date(2026, 1, 1),
            catalogs: BTreeMap::new(),
            kinds: kinds.iter().map(kind_pattern).collect(),
            dev: dev.iter().map(|pattern| (*pattern).to_owned()).collect(),
        }
    }
}

pub struct AnonymousClient;

impl AuthorizedClient for AnonymousClient {
    fn send(&self, request: HttpRequest) -> anyhow::Result<HttpResponse> {
        HttpClient::new().send(&request, None, AnonymousClient::RESPONSE_LIMIT)
    }
}

impl AnonymousClient {
    const RESPONSE_LIMIT: u64 = 64 << 20;
}

impl Default for RepositoryFixture {
    fn default() -> Self {
        Self::new()
    }
}
