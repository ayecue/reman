use reman_core::plugin::PluginLoader;
use reman_test_support::Fixture;
use reman_worker_client::WorkerLoader;

use crate::support::WorkerFixture;

#[test]
fn should_start_one_process_per_worker_and_run() {
    let fixture = WorkerFixture::new();

    fixture.fixture.write_change_file(
        "release",
        &[("core", "minor"), ("hi/base", "patch"), ("hi/app", "patch")],
        "A release.",
    );

    let reman = fixture.worker_reman();

    assert_eq!(fixture.loader.usage().spawns(), 0);

    WorkerFixture::describe(&reman.load(fixture.fixture.root()).unwrap());
    WorkerFixture::describe(&reman.load(fixture.fixture.root()).unwrap());

    assert_eq!(fixture.loader.usage().spawns(), 1);
    assert_eq!(fixture.loader.usage().calls()["Describe"], 1);
}

#[test]
fn should_read_the_version_states_of_a_workspace_in_one_call() {
    let fixture = WorkerFixture::new();
    let repository = fixture.load_worker_repository().unwrap();
    let history = repository
        .nodes
        .iter()
        .filter(|node| node.language.name() == "history")
        .collect::<Vec<_>>();

    for node in &history {
        let scheme = node.language.version_scheme();

        scheme
            .has_open_version(&repository.root, &node.package)
            .unwrap();
        scheme
            .read_imports(&repository.root, &node.package)
            .unwrap();
    }

    let calls = fixture.loader.usage().calls();

    assert_eq!(history.len(), 4);
    assert_eq!(calls["ReadVersionStates"], 2);
    assert_eq!(calls["ReadPackages"], 3);
}

#[test]
fn should_write_the_versions_of_a_workspace_in_one_call() {
    let fixture = WorkerFixture::new();

    fixture
        .fixture
        .write_change_file("release", &[("core", "minor")], "A release.");

    let repository = fixture.load_worker_repository().unwrap();
    let preparation = Fixture::prepare(&repository).unwrap();
    let calls = fixture.loader.usage().calls();

    assert!(preparation.plan.releases.len() > 1);
    assert_eq!(calls["WriteVersions"], 1);
    assert_eq!(calls["WriteLockVersions"], 1);
}

#[test]
fn should_name_a_worker_that_stops_during_a_call() {
    let fixture = WorkerFixture::new();

    fixture
        .fixture
        .write_file("crash/history-workspace", "")
        .write_file("crash/reman.toml", "[workspace]\nlanguage = \"history\"\n");

    let error = format!("{:#}", fixture.load_worker_repository().err().unwrap());

    assert!(
        error.contains(&format!(
            "the worker `test` ({}) stopped during `ReadPackages`",
            WorkerFixture::WORKER
        )),
        "{error}"
    );
    assert!(
        error.contains("the history ecosystem stops at the workspace crash"),
        "{error}"
    );
}

#[test]
fn should_name_a_worker_of_another_protocol_major() {
    let fixture = WorkerFixture::new();

    fixture.fixture.write_file(
        "reman.toml",
        &format!(
            "{}\n{}",
            reman_test_support::Fixture::ROOT_FILE,
            WorkerFixture::create_plugin_text(WorkerFixture::LATER_WORKER)
        ),
    );

    let error = format!("{:#}", fixture.load_worker_repository().err().unwrap());

    assert!(
        error.contains(&format!(
            "the worker `test` ({}) is incompatible with this reman: The provider is at version 2.0 which does \
             not satisfy the client requirement of 1.x. Please update the client.",
            WorkerFixture::LATER_WORKER
        )),
        "{error}"
    );
}

#[test]
fn should_name_a_missing_worker() {
    let fixture = WorkerFixture::with_worker("missing-worker");

    let error = format!("{:#}", fixture.load_worker_repository().err().unwrap());

    assert!(
        error.contains("the worker `test` is missing:")
            && error.contains("missing-worker is no file"),
        "{error}"
    );
}

#[test]
fn should_name_an_ecosystem_the_worker_does_not_serve() {
    let fixture = WorkerFixture::new();
    let mut table = WorkerFixture::create_plugin_table(WorkerFixture::WORKER);

    table.ecosystems.push("python".to_owned());

    let error = format!(
        "{:#}",
        fixture
            .loader
            .load(fixture.fixture.root(), "test", &table)
            .err()
            .unwrap()
    );

    assert_eq!(error, "the worker `test` serves no ecosystem `python`");
}

#[test]
fn should_refuse_plugins_without_a_loader() {
    let fixture = WorkerFixture::new();
    let reman = reman_core::Reman::builder()
        .version_control(fixture.fixture.vcs.clone())
        .build()
        .unwrap();

    let error = format!("{:#}", reman.load(fixture.fixture.root()).err().unwrap());

    assert_eq!(
        error,
        "reman.toml: this reman runs no plugins ([plugins.test])"
    );
}

#[test]
fn should_not_start_a_plugin_with_in_process_ecosystems() {
    let fixture = WorkerFixture::new();
    let loader = WorkerLoader::new();
    let reman = fixture
        .fixture
        .builder()
        .plugin_loader(loader.clone())
        .build()
        .unwrap();

    reman.load(fixture.fixture.root()).unwrap();

    assert_eq!(loader.usage().spawns(), 0);
}
