use std::time::{Duration, SystemTime};

use reman_es_core::Package;
use reman_pm_cargo::CratesIndex;
use reman_pm_core::{HttpClient, Registry};
use reman_test_support::FileServer;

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

    server.serve(
        "re/ma/reman-core",
        b"{\"name\":\"reman-core\",\"vers\":\"0.1.0\"}\n{\"name\":\"reman-core\",\"vers\":\"0.2.0\"}\n",
    );

    assert!(
        index
            .has_version(&http, &create_package("reman-core"), "0.2.0")
            .unwrap()
    );
    assert!(
        !index
            .has_version(&http, &create_package("reman-core"), "0.3.0")
            .unwrap()
    );
    assert!(
        !index
            .has_version(&http, &create_package("reman-cli"), "0.1.0")
            .unwrap(),
        "a crate the index lacks"
    );
}

#[test]
fn should_publish_the_packages_with_the_locked_dependencies() {
    let packages = [create_package("core"), create_package("app")];

    assert_eq!(
        CratesIndex::CRATES_IO
            .publish_command(&packages.iter().collect::<Vec<_>>())
            .join(" "),
        "cargo publish --locked --package core --package app"
    );
    assert_eq!(
        CratesIndex::CRATES_IO.token_variables(),
        ["CARGO_REGISTRY_TOKEN"]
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
        CratesIndex::CRATES_IO.retry_time(stderr),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_084_309))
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
        assert_eq!(CratesIndex::CRATES_IO.retry_time(stderr), None, "{stderr}");
    }
}
