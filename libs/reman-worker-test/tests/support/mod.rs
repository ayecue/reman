pub mod distribution;

use reman_core::Reman;
use reman_core::config::PluginTable;
use reman_core::plugin::{Plugin, PluginLoader};
use reman_core::repository::Repository;
use reman_core::tasks::Mode;
use reman_es_core::{DefaultTaskTable, Scope};
use reman_test_support::Fixture;
use reman_worker_client::WorkerLoader;
use reman_worker_test::HistoryFake;

pub struct WorkerFixture {
    pub fixture: Fixture,
    pub loader: WorkerLoader,
}

impl WorkerFixture {
    pub const LATER_WORKER: &str = env!("CARGO_BIN_EXE_reman-test-worker-2");
    pub const LOCK_TEXT: &str = "version = 4\n\n[[package]]\nname = \"core\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"left\"\nversion = \"0.1.0\"\ndependencies = [\n \"core\",\n \"serde\",\n]\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.1\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";
    pub const WORKER: &str = env!("CARGO_BIN_EXE_reman-test-worker");

    pub fn new() -> Self {
        Self::with_worker(Self::WORKER)
    }

    pub fn with_worker(path: &str) -> Self {
        Self::with_plugin_text(&Self::create_plugin_text(path))
    }

    pub fn with_plugin_text(plugin_text: &str) -> Self {
        let fixture = Fixture::with_ecosystems(|builder| builder.ecosystem(HistoryFake));

        fixture
            .write_file(
                "reman.toml",
                &format!(
                    "{}\n[languages.history]\nlock = \"history lock {{folders}}\"\n\n{}",
                    Fixture::ROOT_FILE,
                    plugin_text
                ),
            )
            .write_file("rs/Cargo.lock", Self::LOCK_TEXT)
            .write_diamond();
        fixture
            .write_file(
                "rs/right/Cargo.toml",
                "[package]\nname = \"right\"\nversion.workspace = true\nedition = \"2024\"\n\n[dependencies]\ncore = { path = \"../core\" }\n",
            )
            .write_file("hi/history-workspace", "")
            .write_file("hi/reman.toml", "[workspace]\nlanguage = \"history\"\n")
            .write_history_package("hi", "app", true, &["base"])
            .write_history_package("hi", "base", true, &[])
            .write_history_package("hi", "tool", false, &[])
            .write_file("more/history-workspace", "")
            .write_file("more/reman.toml", "[workspace]\nlanguage = \"history\"\n")
            .write_history_package("more", "extra", true, &["base"])
            .write_release_record()
            .commit();

        WorkerFixture {
            fixture,
            loader: WorkerLoader::new(),
        }
    }

    pub fn create_plugin_text(path: &str) -> String {
        format!(
            "[plugins.test]\npath = {path:?}\necosystems = [\"rust\", \"history\"]\npackage-managers = [\"cargo\"]\n"
        )
    }

    pub fn create_plugin_table(path: &str) -> PluginTable {
        PluginTable {
            path: Some(path.to_owned()),
            ecosystems: vec!["rust".to_owned(), "history".to_owned()],
            package_managers: vec!["cargo".to_owned()],
            ..PluginTable::default()
        }
    }

    pub fn worker_reman(&self) -> Reman {
        Reman::builder()
            .version_control(self.fixture.vcs.clone())
            .host(self.fixture.host.clone())
            .plugin_loader(self.loader.clone())
            .build()
            .unwrap()
    }

    pub fn load_worker_repository(&self) -> anyhow::Result<Repository> {
        self.worker_reman().load(self.fixture.root())
    }

    pub fn load_plugin(&self) -> Plugin {
        self.loader
            .load(
                self.fixture.root(),
                "test",
                &Self::create_plugin_table(Self::WORKER),
            )
            .unwrap()
    }

    pub fn describe_tasks(table: &DefaultTaskTable) -> String {
        table.render().unwrap()
    }

    pub fn describe(repository: &Repository) -> Vec<String> {
        let mut lines = repository
            .nodes
            .iter()
            .map(|node| {
                format!(
                    "{} {} workspace {} {:?}",
                    node.id,
                    node.language.name(),
                    node.workspace,
                    node.package
                )
            })
            .collect::<Vec<_>>();

        lines.extend(Fixture::format_edges(repository, Scope::Normal));
        lines.extend(Fixture::format_edges(repository, Scope::Dev));
        lines.extend(Fixture::select_commands(
            repository,
            Mode::Run,
            &["lint", "unit"],
            None,
        ));

        let preparation = Fixture::prepare(repository).unwrap();

        lines.extend(Fixture::format_versions(repository, &preparation.plan));
        lines.extend(
            preparation
                .edits
                .writes()
                .into_iter()
                .map(|(path, text)| format!("{}:\n{text}", path.display())),
        );
        lines.extend(preparation.locks.iter().map(|lock| lock.command.clone()));

        lines
    }
}

pub trait HistoryPackageWriter {
    fn write_history_package(
        &self,
        workspace: &str,
        name: &str,
        open: bool,
        imports: &[&str],
    ) -> &Self;
}

impl HistoryPackageWriter for Fixture {
    fn write_history_package(
        &self,
        workspace: &str,
        name: &str,
        open: bool,
        imports: &[&str],
    ) -> &Self {
        self.write_file(
            &format!("{workspace}/{name}/history.toml"),
            &format!("version = \"1.0\"\nopen = {open}\nimports = {imports:?}\n"),
        )
        .write_file(
            &format!("{workspace}/{name}/reman.toml"),
            "[project]\nkind = \"library\"\n",
        )
        .write_file(
            &format!("{workspace}/{name}/CHANGELOG.md"),
            &format!("# {name}\n"),
        )
    }
}
