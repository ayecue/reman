use std::path::{Path, PathBuf};

use reman_core::edits::EditTable;
use reman_es_core::{Ecosystem, FileTree, PackageDiscovery, VersionChange};
use reman_es_rust::Rust;
use reman_pm_cargo::Cargo;
use reman_pm_core::PackageManager;
use reman_worker_test::HistoryFake;

use crate::support::WorkerFixture;

#[test]
fn should_load_and_release_a_repository_through_the_worker_as_in_process() {
    let fixture = WorkerFixture::new();

    fixture.fixture.write_change_file(
        "release",
        &[
            ("core", "minor"),
            ("hi/base", "patch"),
            ("hi/app", "patch"),
            ("hi/extra", "patch"),
        ],
        "A release.",
    );

    let in_process = WorkerFixture::describe(&fixture.fixture.repository());
    let worker = WorkerFixture::describe(&fixture.load_worker_repository().unwrap());

    assert_eq!(worker, in_process);
    assert!(
        in_process.iter().any(|line| line
            .contains("version_group: Some(\"rs/Cargo.toml [workspace.package] version\")")),
        "{in_process:#?}"
    );
    assert!(
        in_process
            .iter()
            .any(|line| line.starts_with("history lock ")),
        "{in_process:#?}"
    );
    assert!(
        in_process
            .iter()
            .any(|line| line.contains("hi: history check")),
        "{in_process:#?}"
    );
}

#[test]
fn should_respond_to_each_ecosystem_call_as_in_process() {
    let fixture = WorkerFixture::new();
    let plugin = fixture.load_plugin();
    let root = fixture.fixture.root();
    let folders = ["target".to_owned()];
    let tree = FileTree::new(root, &folders);
    let files = [
        PathBuf::from("rs/Cargo.toml"),
        PathBuf::from("hi/history-workspace"),
        PathBuf::from("more/history-workspace"),
    ];
    let local: [&dyn Ecosystem; 2] = [&Rust, &HistoryFake];

    for (remote, local) in plugin.ecosystems.iter().zip(local) {
        assert_eq!(remote.name(), local.name());
        assert_eq!(remote.prefix(), local.prefix());
        assert_eq!(
            remote.version_scheme().source(),
            local.version_scheme().source()
        );
        assert_eq!(
            WorkerFixture::describe_tasks(&remote.task_defaults().unwrap()),
            WorkerFixture::describe_tasks(&local.task_defaults().unwrap())
        );

        let options = toml::from_str::<toml::Table>("lock = \"lock {folders}\"").unwrap();

        assert_eq!(
            format!(
                "{:?}",
                remote
                    .check_options(&options)
                    .map_err(|error| error.to_string())
            ),
            format!(
                "{:?}",
                local
                    .check_options(&options)
                    .map_err(|error| error.to_string())
            )
        );
        assert_eq!(
            format!(
                "{:?}",
                remote
                    .version_scheme()
                    .lock_command(&options, "a b")
                    .map_err(|error| error.to_string())
            ),
            format!(
                "{:?}",
                local
                    .version_scheme()
                    .lock_command(&options, "a b")
                    .map_err(|error| error.to_string())
            )
        );

        let (Some(remote_discovery), Some(local_discovery)) =
            (remote.discovery(), local.discovery())
        else {
            assert_eq!(remote.discovery().is_some(), local.discovery().is_some());

            continue;
        };
        let workspaces = local_discovery.find_workspaces(&tree, &files).unwrap();

        assert_eq!(
            remote_discovery.find_workspaces(&tree, &files).unwrap(),
            workspaces
        );

        for workspace in &workspaces {
            let packages = local_discovery.packages(&tree, workspace).unwrap();

            assert_eq!(
                format!("{:?}", remote_discovery.packages(&tree, workspace).unwrap()),
                format!("{packages:?}")
            );

            for package in &packages {
                let scheme = (remote.version_scheme(), local.version_scheme());

                assert_eq!(
                    scheme.0.has_open_version(root, package).unwrap(),
                    scheme.1.has_open_version(root, package).unwrap()
                );
                assert_eq!(
                    scheme.0.read_imports(root, package).unwrap(),
                    scheme.1.read_imports(root, package).unwrap()
                );
                assert_eq!(
                    scheme.0.version_file(root, package).unwrap(),
                    scheme.1.version_file(root, package).unwrap()
                );
            }
        }
    }
}

#[test]
fn should_write_versions_as_in_process() {
    let fixture = WorkerFixture::new();
    let plugin = fixture.load_plugin();
    let root = fixture.fixture.root();
    let folders = ["target".to_owned()];
    let tree = FileTree::new(root, &folders);
    let workspaces = [PathBuf::from("rs")];
    let packages = Cargo.packages(&tree, Path::new("rs")).unwrap();
    let changes = ["core", "left"].map(|name| VersionChange {
        package: packages
            .iter()
            .find(|package| package.name == name)
            .unwrap(),
        previous: "0.1.0",
        version: "0.2.0",
        workspaces: &workspaces,
    });
    let mut remote = EditTable::new(FileTree::new(root, &folders));
    let mut local = EditTable::new(FileTree::new(root, &folders));

    plugin.ecosystems[0]
        .version_scheme()
        .write_versions(&changes, &mut remote)
        .unwrap();
    plugin.package_managers[0]
        .lock_file_handler()
        .unwrap()
        .write_versions(&changes, &mut remote)
        .unwrap();
    Rust.version_scheme()
        .write_versions(&changes, &mut local)
        .unwrap();
    Cargo
        .lock_file_handler()
        .unwrap()
        .write_versions(&changes, &mut local)
        .unwrap();

    assert_eq!(remote.writes(), local.writes());
    assert_eq!(remote.writes().len(), 3);
}

#[test]
fn should_respond_to_each_package_manager_call_as_in_process() {
    let fixture = WorkerFixture::new();
    let plugin = fixture.load_plugin();
    let root = fixture.fixture.root();
    let remote = &plugin.package_managers[0];
    let workspace = Path::new("rs");
    let after = WorkerFixture::LOCK_TEXT.replace("1.0.1", "1.0.2");

    assert_eq!(remote.name(), Cargo.name());
    assert_eq!(remote.ecosystem(), Cargo.ecosystem());
    assert_eq!(remote.build_folders(), Cargo.build_folders());
    assert_eq!(
        remote.detect(root, workspace).unwrap(),
        Cargo.detect(root, workspace).unwrap()
    );
    assert_eq!(
        WorkerFixture::describe_tasks(&remote.task_defaults().unwrap()),
        WorkerFixture::describe_tasks(&Cargo.task_defaults().unwrap())
    );

    let (remote, local) = (
        remote.lock_file_handler().unwrap(),
        Cargo.lock_file_handler().unwrap(),
    );
    let lock = Path::new("rs/Cargo.lock");
    let registry = local
        .parse_registry_packages(WorkerFixture::LOCK_TEXT)
        .unwrap();
    let updates = [("serde", "1.0.2".to_owned())];

    assert_eq!(
        remote.lock_files(workspace).unwrap(),
        local.lock_files(workspace).unwrap()
    );
    assert_eq!(
        remote
            .lock_changes(lock, WorkerFixture::LOCK_TEXT, &after)
            .unwrap(),
        local
            .lock_changes(lock, WorkerFixture::LOCK_TEXT, &after)
            .unwrap()
    );
    assert_eq!(
        remote
            .parse_registry_packages(WorkerFixture::LOCK_TEXT)
            .unwrap(),
        registry
    );
    assert_eq!(registry.len(), 1);
    assert_eq!(
        remote
            .update_command(WorkerFixture::LOCK_TEXT, &updates, 1)
            .unwrap(),
        local
            .update_command(WorkerFixture::LOCK_TEXT, &updates, 1)
            .unwrap()
    );
}

#[test]
fn should_report_the_worker_s_failure_of_a_call() {
    let fixture = WorkerFixture::new();
    let plugin = fixture.load_plugin();
    let options = toml::from_str::<toml::Table>("").unwrap();

    let error = plugin.ecosystems[1]
        .version_scheme()
        .lock_command(&options, "a")
        .unwrap_err();

    assert_eq!(
        error.to_string(),
        "[languages.history] has no `lock` command"
    );
}
