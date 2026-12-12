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
