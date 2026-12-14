use reman_core::check::Check;

use crate::support::RepositoryFixture;
use crate::support::release::{apply, create_diamond};

#[test]
fn should_report_a_changed_project_no_change_file_names() {
    let fixture = create_diamond();

    fixture.write_file("rs/core/src/lib.rs", "pub fn change() {}\n");

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
}

#[test]
fn should_accept_a_changed_project_named_none() {
    let fixture = create_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "// A comment.\n")
        .write_change_file("comment", &[("core", "none")], "");

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn should_count_changes_from_the_last_release_when_it_came_after_the_base() {
    let fixture = create_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "// A comment.\n")
        .write_change_file("comment", &[("core", "none")], "")
        .commit();
    apply(&fixture.repository());
    fixture.commit();

    let report = Check::run(&fixture.repository(), Some("HEAD~2")).unwrap();

    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn should_accept_a_change_matching_skip() {
    let fixture = create_diamond();

    fixture.write_file("rs/core/tests/main.rs", "#[test]\nfn should_pass() {}\n");

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn should_report_a_shipped_package_without_a_project() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_crate("rs", "helpers", &[], None)
        .write_crate("rs", "app", &["helpers"], Some("app"))
        .write_release_record()
        .commit();

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert_eq!(
        report.errors,
        ["rs/app ships rs/helpers (its manifest), which has no [project]"]
    );
}

#[test]
fn should_report_released_apps_sharing_a_tag() {
    let fixture = create_diamond();

    fixture
        .write_file(
            "rs/left/reman.toml",
            "[project]\nkind = \"app\"\ntag = \"shared/v{version}\"\n",
        )
        .write_file(
            "rs/app/reman.toml",
            "[project]\nkind = \"app\"\ntag = \"shared/v{version}\"\n",
        )
        .commit();

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert_eq!(
        report.errors,
        ["released apps rs/app and rs/left share the tag shared/v{version}"]
    );
}

#[test]
fn should_accept_a_change_to_build_output() {
    let fixture = create_diamond();

    fixture.write_file("rs/core/target/debug/output", "built\n");

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn should_report_a_project_without_its_changelog() {
    let fixture = create_diamond();

    std::fs::remove_file(fixture.root().join("rs/left/CHANGELOG.md")).unwrap();

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert_eq!(
        report.errors,
        ["rs/left has no changelog rs/left/CHANGELOG.md (`reman init` writes one)"]
    );
}
