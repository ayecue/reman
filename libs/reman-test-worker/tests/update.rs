use std::collections::BTreeMap;

use reman_worker_manager::{WorkerLock, WorkerUpdate};

use crate::support::WorkerFixture;

#[test]
fn should_lock_the_newest_version_whose_protocols_this_reman_speaks() {
    let catalogs = WorkerFixture::create_catalogs(&[(
        "test",
        vec![
            WorkerFixture::create_worker("1.0.0", "1.0"),
            WorkerFixture::create_worker("1.2.0", "1.0"),
            WorkerFixture::create_worker("2.0.0", "2.0"),
        ],
    )]);

    let update = WorkerUpdate::choose(
        &WorkerFixture::create_urls(&["test"]),
        &catalogs,
        &WorkerLock::new(),
        &[],
    )
    .unwrap();

    assert_eq!(update.lock.workers["reman-test-worker"].version, "1.2.0");
    assert_eq!(update.report, ["reman-test-worker 1.2.0"]);
}

#[test]
fn should_skip_a_worker_without_a_version_this_reman_speaks() {
    let catalogs = WorkerFixture::create_catalogs(&[(
        "test",
        vec![WorkerFixture::create_worker("2.0.0", "2.0")],
    )]);

    let update = WorkerUpdate::choose(
        &WorkerFixture::create_urls(&["test"]),
        &catalogs,
        &WorkerLock::new(),
        &[],
    )
    .unwrap();

    assert!(update.lock.workers.is_empty());
    assert_eq!(
        update.report,
        [
            "reman-test-worker: skipped, no version of it in the catalog test suits this reman (reman-test-worker 2.0.0: it speaks reman-ecosystem 2.0, and this reman speaks 1.0)"
        ]
    );
}

#[test]
fn should_refuse_two_catalogs_offering_one_worker_or_one_name_of_a_kind() {
    let worker = WorkerFixture::create_worker("1.0.0", "1.0");
    let mut other = worker.clone();

    other.name = "other-worker".to_owned();

    let same_worker =
        WorkerFixture::create_catalogs(&[("a", vec![worker.clone()]), ("b", vec![worker.clone()])]);
    let same_name = WorkerFixture::create_catalogs(&[("a", vec![worker]), ("b", vec![other])]);
    let urls = WorkerFixture::create_urls(&["a", "b"]);

    let errors = [same_worker, same_name].map(|catalogs| {
        WorkerUpdate::choose(&urls, &catalogs, &WorkerLock::new(), &[])
            .err()
            .unwrap()
            .to_string()
    });

    assert_eq!(
        errors[0],
        "the catalogs a and b both offer the worker reman-test-worker: remove one of them from [catalogs] of reman.toml"
    );
    assert_eq!(
        errors[1],
        "the workers other-worker (b) and reman-test-worker (a) both serve the ecosystem `history`: remove one of their catalogs from [catalogs] of reman.toml"
    );
}

#[test]
fn should_update_only_the_named_workers() {
    let mut other = WorkerFixture::create_worker("1.0.0", "1.0");

    other.name = "other-worker".to_owned();
    other.serves = BTreeMap::from([("version-control".to_owned(), vec!["svn".to_owned()])]);
    other.protocols = BTreeMap::from([("reman-vcs".to_owned(), "1.0".to_owned())]);

    let urls = WorkerFixture::create_urls(&["test"]);
    let previous = WorkerUpdate::choose(
        &urls,
        &WorkerFixture::create_catalogs(&[(
            "test",
            vec![WorkerFixture::create_worker("1.0.0", "1.0"), other.clone()],
        )]),
        &WorkerLock::new(),
        &[],
    )
    .unwrap()
    .lock;
    let mut newer_other = other.clone();

    newer_other.version = "1.1.0".to_owned();

    let update = WorkerUpdate::choose(
        &urls,
        &WorkerFixture::create_catalogs(&[(
            "test",
            vec![WorkerFixture::create_worker("1.1.0", "1.0"), newer_other],
        )]),
        &previous,
        &["other-worker".to_owned()],
    )
    .unwrap();

    assert_eq!(update.lock.workers["reman-test-worker"].version, "1.0.0");
    assert_eq!(update.lock.workers["other-worker"].version, "1.1.0");
    assert_eq!(update.report, ["other-worker 1.0.0 -> 1.1.0"]);
}
