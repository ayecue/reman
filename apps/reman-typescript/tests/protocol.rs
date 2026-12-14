use reman_protocol_client::package_manager_client::{self, Detect};
use reman_worker_manager::WorkerKind;
use reman_worker_test_support::TestWorker;

#[test]
fn should_serve_typescript_npm_and_pnpm() {
    let worker = TestWorker::start("reman-typescript", env!("CARGO_BIN_EXE_reman-typescript"));

    assert_eq!(
        worker.list_protocols(),
        [
            "reman-ecosystem 1.0",
            "reman-package-manager 1.0",
            "reman-registry 1.0"
        ]
    );

    assert_eq!(
        worker.list_names(),
        [
            (WorkerKind::Ecosystem, vec!["typescript".to_owned()]),
            (
                WorkerKind::PackageManager,
                vec!["npm".to_owned(), "pnpm".to_owned()]
            ),
            (WorkerKind::Registry, vec!["npm".to_owned()]),
        ]
    );
}

#[test]
fn should_detect_pnpm_by_its_lock_file() {
    let worker = TestWorker::start("reman-typescript", env!("CARGO_BIN_EXE_reman-typescript"));

    std::fs::create_dir_all(worker.root().join("ts")).unwrap();
    std::fs::write(
        worker.root().join("ts/pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\n",
    )
    .unwrap();

    let detect = |package_manager: &str| {
        worker
            .connection
            .call::<package_manager_client::Reman, _, _>(Detect {
                package_manager: package_manager.to_owned().into(),
                workspaces: vec!["ts".to_owned()].into(),
            })
            .unwrap()
            .ok()
            .unwrap()
            .detections
    };

    assert_eq!((detect("pnpm"), detect("npm")), (vec![true], vec![false]));
}
