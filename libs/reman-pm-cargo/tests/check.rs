use reman_core::check::Check;

use crate::support::RepositoryFixture;
use crate::support::check::create_lock_with_serde;

#[test]
fn should_report_a_project_whose_locked_dependency_changed() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_crate("rs", "core", &[], Some("library"))
        .write_crate("rs", "left", &[], Some("library"))
        .write_file("rs/Cargo.lock", &create_lock_with_serde("1.0.0"))
        .write_release_record()
        .commit()
        .write_file("rs/Cargo.lock", &create_lock_with_serde("1.0.1"));

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert!(
        report.errors.len() == 1 && report.errors[0].starts_with("rs/core changed"),
        "{:?}",
        report.errors
    );
}
