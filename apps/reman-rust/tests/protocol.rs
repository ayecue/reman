use reman_protocol_client::package_manager_client::{self, ReadPackages};
use reman_worker_manager::WorkerKind;
use reman_worker_test_support::TestWorker;

#[test]
fn should_serve_rust_cargo_and_crates_io() {
    let worker = TestWorker::start("reman-rust", env!("CARGO_BIN_EXE_reman-rust")).unwrap();

    assert_eq!(
        worker.list_protocols(),
        [
            "reman-ecosystem 1.0",
            "reman-package-manager 1.1",
            "reman-registry 1.0"
        ]
    );

    assert_eq!(
        worker.list_names(),
        [
            (WorkerKind::Ecosystem, vec!["rust".to_owned()]),
            (WorkerKind::PackageManager, vec!["cargo".to_owned()]),
            (WorkerKind::Registry, vec!["crates.io".to_owned()]),
        ]
    );
    assert_eq!(
        worker.describe().registries[0].token_origins,
        ["https://crates.io"]
    );
}

#[test]
fn should_read_the_packages_of_a_cargo_workspace() {
    let worker = TestWorker::start("reman-rust", env!("CARGO_BIN_EXE_reman-rust")).unwrap();
    let write = |path: &str, text: &str| {
        let path = worker.root().join(path);

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };

    write(
        "rs/Cargo.toml",
        "[workspace]\nmembers = [\"core\"]\nresolver = \"3\"\n",
    );
    write(
        "rs/core/Cargo.toml",
        "[package]\nname = \"core\"\nversion = \"0.3.0\"\nedition = \"2024\"\n",
    );
    write("rs/core/src/lib.rs", "");

    let workspaces = worker
        .collect::<package_manager_client::Reman, _, _>(ReadPackages {
            package_manager: "cargo".into(),
            build_folders: vec!["target".to_owned()].into(),
            workspaces: vec!["rs".to_owned()].into(),
        })
        .unwrap();
    let package = &workspaces[0].workspace.packages[0];

    assert_eq!(
        (
            package.name.as_str(),
            package.path.as_str(),
            package.version.as_deref()
        ),
        ("core", "rs/core", Some("0.3.0"))
    );
}
