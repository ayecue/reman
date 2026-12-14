use std::sync::Arc;

use reman_worker_manager::{WorkerKind, WorkerManager};

use crate::support::WorkerFixture;

#[test]
fn should_describe_an_installed_worker_without_starting_it() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);

    let manager = fixture.open(&lock, &[]);

    assert_eq!(manager.find(WorkerKind::Ecosystem, "history").unwrap(), 0);
    assert_eq!(manager.describe(0).unwrap().hosts[0].name, "probe");
    assert!(!manager.is_started(0));

    assert_eq!(
        WorkerFixture::check_history_options(&manager).as_deref(),
        Some("unknown option `other`")
    );
    assert!(manager.is_started(0));
}

#[test]
fn should_run_one_process_per_worker_for_all_its_protocols() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);

    let manager = fixture.open(&lock, &[]);

    WorkerFixture::check_history_options(&manager);

    let first = WorkerFixture::probe(&manager, "pid");
    let second = WorkerFixture::probe(&manager, "pid");

    assert!(first.is_some());
    assert_eq!(first, second);
    assert_ne!(first, Some(std::process::id().to_string()));
    assert!(Arc::ptr_eq(
        &manager.connect(0).unwrap(),
        &manager.connect(0).unwrap()
    ));
}

#[test]
fn should_stop_the_workers_when_the_run_ends() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();
    let exit_file = fixture.root().join("exit");

    fixture.install(&lock);

    let manager = fixture.open(
        &lock,
        &[("REMAN_TEST_EXIT_FILE", exit_file.to_str().unwrap())],
    );

    WorkerFixture::probe(&manager, "pid");

    assert!(!exit_file.exists());

    drop(manager);

    assert!(exit_file.exists());
}

#[test]
fn should_start_workers_without_the_token_variables() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);

    let manager = fixture.open(
        &lock,
        &[
            ("GITHUB_TOKEN", "github-secret"),
            ("ACTIONS_ID_TOKEN_REQUEST_TOKEN", "identity-secret"),
            ("REMAN_PROBE_TOKEN", "probe-secret"),
            ("REMAN_TEST_VISIBLE", "visible"),
        ],
    );

    assert_eq!(WorkerFixture::probe(&manager, "env:GITHUB_TOKEN"), None);
    assert_eq!(
        WorkerFixture::probe(&manager, "env:ACTIONS_ID_TOKEN_REQUEST_TOKEN"),
        None
    );
    assert_eq!(
        WorkerFixture::probe(&manager, "env:REMAN_PROBE_TOKEN"),
        None
    );
    assert_eq!(
        WorkerFixture::probe(&manager, "env:REMAN_TEST_VISIBLE").as_deref(),
        Some("visible")
    );
}

#[test]
fn should_name_the_kind_and_name_no_worker_serves() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);

    let manager = fixture.open(&lock, &[]);

    assert_eq!(
        manager
            .find(WorkerKind::PackageManager, "cargo")
            .unwrap_err()
            .to_string(),
        "no worker serves the package manager `cargo`: add a catalog that offers one to [catalogs] of reman.toml, then run `reman workers update` and `reman workers install`"
    );
    assert!(!WorkerManager::KNOWN_TOKEN_VARIABLES.is_empty());
}
