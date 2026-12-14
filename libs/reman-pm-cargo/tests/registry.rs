use std::path::Path;
use std::time::{Duration, SystemTime};

use reman_es_core::Package;
use reman_http::HttpClient;
use reman_pm_cargo::{CargoHome, CratesIndex};
use reman_pm_core::{Registry, UploadFailure};
use reman_test_support::{AnonymousClient, FileServer};

fn create_package(name: &str) -> Package {
    Package {
        name: name.to_owned(),
        path: name.into(),
        version: Some("0.1.0".to_owned()),
        version_group: None,
        dependencies: Vec::new(),
        references: Vec::new(),
        is_private: false,
        binary: false,
        library: true,
    }
}

#[test]
fn should_place_a_crate_in_the_sparse_index_by_its_name() {
    assert_eq!(
        ["a", "ab", "abc", "Reman-Core"].map(CratesIndex::file_path),
        ["1/a", "2/ab", "3/a/abc", "re/ma/reman-core"]
    );
}

#[test]
fn should_find_the_versions_the_index_lists() {
    let server = FileServer::new();
    let index = CratesIndex::new(&server.url(""));
    let http = HttpClient::new();

    server.add_file(
        "re/ma/reman-core",
        b"{\"name\":\"reman-core\",\"vers\":\"0.1.0\"}\n{\"name\":\"reman-core\",\"vers\":\"0.2.0\"}\n",
    );

    assert!(
        index
            .has_version(&http, &AnonymousClient, "reman-core", "0.2.0")
            .unwrap()
    );
    assert!(
        !index
            .has_version(&http, &AnonymousClient, "reman-core", "0.3.0")
            .unwrap()
    );
    assert!(
        !index
            .has_version(&http, &AnonymousClient, "reman-cli", "0.1.0")
            .unwrap(),
        "a crate the index lacks"
    );
}

#[test]
fn should_publish_with_locked_dependencies_and_a_separate_target_folder() {
    let root = tempfile::tempdir().unwrap();
    let cargo_home = tempfile::tempdir().unwrap();
    let packages = [create_package("core"), create_package("app")];
    let plan = CratesIndex::create_publish_plan(
        root.path(),
        &CargoHome::new(cargo_home.path().to_owned()),
        Path::new("rs"),
        &packages.iter().collect::<Vec<_>>(),
    )
    .unwrap();

    assert_eq!(
        plan.steps
            .iter()
            .map(|step| (
                step.packages.join(" "),
                step.commands
                    .iter()
                    .map(|command| format!("{}: {}", command.describe_folder(), command.format()))
                    .collect::<Vec<_>>()
            ))
            .collect::<Vec<_>>(),
        [(
            "core app".to_owned(),
            vec![
                "rs: CARGO_TARGET_DIR=target/publish cargo publish --locked --package core --package app"
                    .to_owned()
            ]
        )]
    );
    assert_eq!(plan.removals, [root.path().join("rs/target/publish")]);
    assert_eq!(
        CratesIndex::CRATES_IO.token_variables(),
        ["CARGO_REGISTRY_TOKEN"]
    );
    assert_eq!(
        CratesIndex::CRATES_IO.token_origins(),
        ["https://crates.io"]
    );
}

#[test]
fn should_read_the_retry_time_of_a_rate_limit() {
    let stderr = "   Uploading reman-core v0.1.0 (/reman/libs/reman-core)\nerror: failed to publish reman-core v0.1.0 \
                  to registry at https://crates.io\n\nCaused by:\n  the remote server responded with an error (status \
                  429 Too Many Requests): You have published too many new crates in a short period of time. Please \
                  try again after Sat, 12 Dec 2026 14:05:09 GMT and see https://crates.io/docs/rate-limits for more \
                  information on our rate limits.\n";

    assert_eq!(
        CratesIndex::CRATES_IO.classify_failure(stderr),
        UploadFailure::RateLimit(SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_084_309))
    );
}

#[test]
fn should_read_no_retry_time_from_other_failures() {
    for stderr in [
        "error: failed to verify package tarball",
        "the remote server responded with an error (status 403 Forbidden): try again after Sat, 12 Dec 2026 14:05:09 GMT",
        "status 429 Too Many Requests: Please try again after Xyz, 99 Abc 2026 99:99:99 GMT",
        "status 429 Too Many Requests: Please try again later",
    ] {
        assert_eq!(
            CratesIndex::CRATES_IO.classify_failure(stderr),
            UploadFailure::Other,
            "{stderr}"
        );
    }
}

#[test]
fn should_remove_the_unpacked_local_registry_folders_of_the_published_versions_only() {
    let cargo_home = tempfile::tempdir().unwrap();
    let sources = cargo_home.path().join("registry/src");
    let registry_folders = [
        "-51faa3f4ef1fb7a4/core-0.1.0",
        "-51faa3f4ef1fb7a4/core-0.2.0",
        "-51faa3f4ef1fb7a4/other-0.1.0",
        "-a757ae4ed603f621/app-0.1.0",
        "-a757ae4ed603f621/app-core-0.1.0",
        "index.crates.io-1949cf8c6b5b557f/core-0.1.0",
    ];

    for folder in registry_folders {
        std::fs::create_dir_all(sources.join(folder).join("src")).unwrap();
        std::fs::write(sources.join(folder).join("src/lib.rs"), "").unwrap();
    }

    let packages = [create_package("core"), create_package("app")];
    let mut removals = CargoHome::new(cargo_home.path().to_owned())
        .find_registry_sources(&packages.iter().collect::<Vec<_>>())
        .unwrap();

    removals.sort();

    assert_eq!(
        removals,
        [
            sources.join("-51faa3f4ef1fb7a4/core-0.1.0"),
            sources.join("-a757ae4ed603f621/app-0.1.0"),
        ]
    );
}

#[test]
fn should_accept_an_absent_registry_source_folder() {
    let cargo_home = tempfile::tempdir().unwrap();

    assert!(
        CargoHome::new(cargo_home.path().to_owned())
            .find_registry_sources(&[&create_package("core")])
            .unwrap()
            .is_empty()
    );
}
