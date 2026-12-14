use reman_worker_manager::{Catalog, Incompatibility, WorkerLock};

use crate::support::WorkerFixture;

#[test]
fn should_read_a_catalog_it_renders() {
    let catalog = Catalog {
        format: Catalog::FORMAT,
        workers: vec![WorkerFixture::create_worker("1.0.0", "1.0")],
    };

    assert_eq!(Catalog::parse(&catalog.render().unwrap()).unwrap(), catalog);
}

#[test]
fn should_refuse_a_catalog_of_another_format_or_with_an_unverifiable_binary() {
    let worker = WorkerFixture::create_worker("1.0.0", "1.0");
    let render = |worker: &reman_worker_manager::CatalogWorker, format: u32| {
        Catalog {
            format,
            workers: vec![worker.clone()],
        }
        .render()
        .unwrap()
    };
    let mut invalid_hash = worker.clone();
    let mut plain_http = worker.clone();

    invalid_hash.targets.values_mut().next().unwrap().sha256 = "ABC".to_owned();
    plain_http.targets.values_mut().next().unwrap().url =
        "http://example.com/reman-test-worker".to_owned();

    let errors = [
        render(&worker, 2),
        render(&invalid_hash, Catalog::FORMAT),
        render(&plain_http, Catalog::FORMAT),
    ]
    .map(|text| format!("{:#}", Catalog::parse(&text).unwrap_err()));

    assert!(errors[0].contains("format 2 is unknown"), "{}", errors[0]);
    assert!(
        errors[1].contains("is not a lowercase hexadecimal SHA-256"),
        "{}",
        errors[1]
    );
    assert!(
        errors[2].contains("HTTP is for the local host only"),
        "{}",
        errors[2]
    );
}

#[test]
fn should_find_a_worker_of_another_protocol_major_or_kind_incompatible() {
    let mut unknown_kind = WorkerFixture::create_worker("1.0.0", "1.0");

    unknown_kind
        .serves
        .insert("formatter".to_owned(), vec!["prettier".to_owned()]);

    assert_eq!(
        WorkerFixture::create_worker("1.0.0", "1.3").find_incompatibility(),
        None
    );
    assert_eq!(
        WorkerFixture::create_worker("1.0.0", "2.0")
            .find_incompatibility()
            .unwrap()
            .to_string(),
        "it speaks reman-ecosystem 2.0, and this reman speaks 1.0"
    );
    assert_eq!(
        unknown_kind.find_incompatibility(),
        Some(Incompatibility::UnknownKind("formatter".to_owned()))
    );
}

#[test]
fn should_read_a_lock_it_writes_and_refuse_another_format() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    lock.write(fixture.root()).unwrap();

    let text = std::fs::read_to_string(fixture.root().join(WorkerLock::FILE_NAME)).unwrap();

    assert_eq!(WorkerLock::read(fixture.root()).unwrap(), lock);
    assert!(text.contains("format = 2\n"), "{text}");
    assert!(
        text.contains("[workers.reman-test-worker]\ncatalog = \"test\"\nversion = \"1.0.0\"\n"),
        "{text}"
    );
    assert!(
        format!(
            "{:#}",
            WorkerLock::parse(&text.replace("format = 2", "format = 1")).unwrap_err()
        )
        .contains("format 1 is unknown to this reman")
    );
}

#[test]
fn should_list_a_binary_per_target_under_what_it_describes() {
    let output = tempfile::tempdir().unwrap();
    let binaries = tempfile::tempdir().unwrap();
    let binary = binaries.path().join("reman-test-worker");
    let environment = WorkerFixture::create_environment(&[]);

    std::fs::copy(WorkerFixture::WORKER, &binary).unwrap();

    let mut folder = reman_worker_manager::CatalogFolder::open(output.path()).unwrap();
    let lines = ["aarch64-apple-darwin", "x86_64-pc-windows-msvc"].map(|target| {
        folder
            .add(
                &binary,
                "1.2.0",
                target,
                "https://example.com/v1.2.0/",
                &environment,
            )
            .unwrap()
    });
    let catalog =
        Catalog::parse(&std::fs::read_to_string(output.path().join(Catalog::FILE_NAME)).unwrap())
            .unwrap();
    let worker = &catalog.workers[0];

    assert_eq!(
        lines,
        [
            "reman-test-worker 1.2.0 for aarch64-apple-darwin: reman-test-worker-aarch64-apple-darwin",
            "reman-test-worker 1.2.0 for x86_64-pc-windows-msvc: reman-test-worker-x86_64-pc-windows-msvc.exe",
        ]
    );
    assert_eq!(catalog.workers.len(), 1);
    assert_eq!(
        worker.serves,
        WorkerFixture::create_worker("1.2.0", "1.0").serves
    );
    assert_eq!(
        worker.protocols,
        WorkerFixture::create_worker("1.2.0", "1.0").protocols
    );
    assert_eq!(
        worker.targets["x86_64-pc-windows-msvc"].url,
        "https://example.com/v1.2.0/reman-test-worker-x86_64-pc-windows-msvc.exe"
    );
    assert!(
        output
            .path()
            .join("reman-test-worker-aarch64-apple-darwin")
            .is_file()
    );
}

#[test]
fn should_read_a_file_url_of_this_machine_only() {
    use reman_worker_manager::{FileUrl, WorkerBinary};

    let path = std::env::temp_dir()
        .join("a folder")
        .join("reman-catalog.json");
    let url = FileUrl::from_path(&path).unwrap();

    assert_eq!(FileUrl::to_path(&url).unwrap(), path);
    assert!(url.contains("a%20folder"), "{url}");
    assert_eq!(
        FileUrl::to_path("file://example.com/reman-catalog.json")
            .unwrap_err()
            .to_string(),
        "`file://example.com/reman-catalog.json` names another host; a file:// URL names a file of this machine"
    );
    assert!(WorkerBinary::check_url("file://localhost/tmp/worker").is_ok());
    assert!(WorkerBinary::check_url("ftp://example.com/worker").is_err());
}

#[test]
fn should_merge_the_catalogs_of_each_target_with_their_binaries() {
    let binaries = tempfile::tempdir().unwrap();
    let binary = binaries.path().join("reman-test-worker");
    let environment = WorkerFixture::create_environment(&[]);
    let targets = ["aarch64-apple-darwin", "x86_64-pc-windows-msvc"];
    let folders = targets.map(|_| tempfile::tempdir().unwrap());
    let release = tempfile::tempdir().unwrap();

    std::fs::copy(WorkerFixture::WORKER, &binary).unwrap();

    for (target, folder) in targets.iter().zip(&folders) {
        reman_worker_manager::CatalogFolder::open(folder.path())
            .unwrap()
            .add(
                &binary,
                "1.2.0",
                target,
                "https://example.com/v1.2.0/",
                &environment,
            )
            .unwrap();
    }

    let mut merged = reman_worker_manager::CatalogFolder::open(release.path()).unwrap();

    for folder in &folders {
        merged.merge(folder.path()).unwrap();
    }

    let catalog =
        Catalog::parse(&std::fs::read_to_string(release.path().join(Catalog::FILE_NAME)).unwrap())
            .unwrap();

    assert_eq!(
        catalog.workers[0].targets.keys().collect::<Vec<_>>(),
        targets.iter().collect::<Vec<_>>()
    );
    assert!(
        release
            .path()
            .join("reman-test-worker-x86_64-pc-windows-msvc.exe")
            .is_file()
    );

    std::fs::write(
        folders[0]
            .path()
            .join("reman-test-worker-aarch64-apple-darwin"),
        "changed",
    )
    .unwrap();

    let error = merged.merge(folders[0].path()).unwrap_err().to_string();

    assert!(
        error.ends_with(
            "reman-test-worker-aarch64-apple-darwin doesn't match its SHA-256 in its catalog"
        ),
        "{error}"
    );
}
