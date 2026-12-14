use reman_worker_manager::{WorkerManager, WorkerState};

use crate::support::WorkerFixture;

#[test]
fn should_install_the_locked_worker_from_a_catalog_on_the_local_host() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    let report = fixture.install(&lock);
    let path = fixture.binary_path(&lock);

    assert_eq!(
        report,
        [format!(
            "reman-test-worker 1.0.0: installed {}",
            path.display()
        )]
    );
    assert_eq!(
        fixture.store().list(&lock)[0].state,
        WorkerState::Ready(path)
    );
    assert_eq!(
        fixture.install(&lock),
        ["reman-test-worker 1.0.0: installed"]
    );
}

#[test]
fn should_refuse_a_binary_whose_sha256_differs_from_the_lock() {
    let fixture = WorkerFixture::new();
    let mut lock = fixture.update();

    fixture.server.add_file("reman-test-worker", b"replaced");

    let error = fixture
        .store()
        .install(
            &lock,
            fixture.root(),
            &WorkerFixture::create_environment(&[]),
        )
        .unwrap_err()
        .to_string();

    assert!(error.contains("so nothing is installed"), "{error}");
    assert!(!fixture.binary_path(&lock).exists());

    lock.workers.values_mut().next().unwrap().version = "1.0.1".to_owned();

    assert_eq!(fixture.store().list(&lock)[0].state, WorkerState::Absent);
}

#[test]
fn should_name_the_install_command_for_a_missing_or_changed_worker() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    let missing = WorkerManager::open(
        fixture.root(),
        &fixture.store(),
        &lock,
        WorkerFixture::create_environment(&[]),
    )
    .err()
    .unwrap()
    .to_string();

    fixture.install(&lock);
    std::fs::write(fixture.binary_path(&lock), b"changed").unwrap();

    let manager = fixture.open(&lock, &[]);
    let changed = format!("{:#}", manager.connect(0).err().unwrap());

    assert_eq!(
        missing,
        "reman-test-worker 1.0.0 isn't installed: run `reman workers install`"
    );
    assert!(
        changed.ends_with("doesn't match reman.lock: run `reman workers install`"),
        "{changed}"
    );
    assert_eq!(fixture.store().list(&lock)[0].state, WorkerState::Corrupt);
}

#[test]
fn should_install_from_a_catalog_on_this_machine() {
    let fixture = WorkerFixture::new();
    let folder = fixture.root().join("catalog folder");
    let binary = fixture.root().join("reman-test-worker");

    std::fs::copy(WorkerFixture::WORKER, &binary).unwrap();

    let url = format!(
        "{}/",
        reman_worker_manager::FileUrl::from_path(&folder).unwrap()
    );
    let mut catalog = reman_worker_manager::CatalogFolder::open(&folder).unwrap();

    catalog
        .add(
            &binary,
            "1.0.0",
            &reman_worker_manager::WorkerStore::host_target(),
            &url,
            &WorkerFixture::create_environment(&[]),
        )
        .unwrap();

    let urls = std::collections::BTreeMap::from([(
        "local".to_owned(),
        format!("{url}reman-catalog.json"),
    )]);
    let lock = reman_worker_manager::WorkerUpdate::choose(
        &urls,
        &reman_worker_manager::WorkerUpdate::fetch(&urls).unwrap(),
        &reman_worker_manager::WorkerLock::new(),
        &[],
    )
    .unwrap()
    .lock;
    let binary_url = &lock.workers["reman-test-worker"]
        .targets
        .values()
        .next()
        .unwrap()
        .url;

    assert!(binary_url.starts_with("file:///"), "{binary_url}");
    assert!(binary_url.contains("catalog%20folder/"), "{binary_url}");
    assert_eq!(
        fixture.install(&lock),
        [format!(
            "reman-test-worker 1.0.0: installed {}",
            fixture.binary_path(&lock).display()
        )]
    );
}

#[test]
fn should_replace_an_installed_binary_that_differs_from_the_lock() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);
    std::fs::write(fixture.binary_path(&lock), b"another build").unwrap();

    let report = fixture.install(&lock);

    assert_eq!(
        report,
        [format!(
            "reman-test-worker 1.0.0: installed {}, replacing a binary that didn't match reman.lock",
            fixture.binary_path(&lock).display()
        )]
    );
    assert!(
        fixture
            .store()
            .verify("reman-test-worker", &lock.workers["reman-test-worker"])
            .is_ok()
    );
}

#[test]
fn should_remove_the_other_development_builds_when_installing_one() {
    let fixture = WorkerFixture::new();
    let mut lock = fixture.update();

    fixture.install(&lock);

    for version in ["1.0.0+dev.aaaaaaa", "1.0.0+dev.bbbbbbb"] {
        lock.workers.values_mut().next().unwrap().version = version.to_owned();
        fixture.install(&lock);
    }

    let mut versions = std::fs::read_dir(fixture.store().root().join("reman-test-worker"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();

    versions.sort();

    assert_eq!(versions, ["1.0.0", "1.0.0+dev.bbbbbbb"]);
}
