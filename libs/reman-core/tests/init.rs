use std::path::Path;

use reman_core::config::Kind;
use reman_core::init::Initializer;

use crate::support::Fixture;
use crate::support::init::{create_options, create_workspace};

#[test]
fn should_guess_an_app_for_a_package_building_a_program() {
    let fixture = create_workspace();

    let outcome =
        Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/cli/reman.toml"))
            .unwrap()
            .unwrap(),
        "[project]\nkind = \"app\"\n"
    );
}

#[test]
fn should_guess_a_library_for_a_package_building_none() {
    let fixture = create_workspace();

    let outcome =
        Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/core/reman.toml"))
            .unwrap()
            .unwrap(),
        "[project]\nkind = \"library\"\n"
    );
}

#[test]
fn should_give_a_private_package_no_project() {
    let fixture = create_workspace();

    let outcome =
        Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/helpers/reman.toml"))
            .unwrap(),
        None
    );
}

#[test]
fn should_make_a_package_a_site_its_glob_matches() {
    let fixture = create_workspace();

    let outcome = Initializer::run(
        &fixture.reman(),
        fixture.root(),
        &create_options(&[], &[(Kind::Site, "rs/c*")]),
    )
    .unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/core/reman.toml"))
            .unwrap()
            .unwrap(),
        "[project]\nkind = \"site\"\n"
    );
}

#[test]
fn should_write_a_workspace_file_for_a_cargo_workspace() {
    let fixture = create_workspace();

    let outcome =
        Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/reman.toml"))
            .unwrap()
            .unwrap(),
        "[workspace]\nlanguage = \"rust\"\n"
    );
}

#[test]
fn should_leave_out_a_package_named_dev() {
    let fixture = create_workspace();

    let outcome = Initializer::run(
        &fixture.reman(),
        fixture.root(),
        &create_options(&["core"], &[]),
    )
    .unwrap();

    assert_eq!(
        outcome.edits.read(Path::new("rs/core/reman.toml")).unwrap(),
        None
    );
}

#[test]
fn should_run_on_a_repository_without_files() {
    let fixture = Fixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();

    let outcome = Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[]));

    assert!(outcome.is_ok());
}

#[test]
fn should_make_a_project_of_a_package_whatever_its_folder_is_named() {
    let fixture = create_workspace();

    let outcome =
        Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/fixtures/reman.toml"))
            .unwrap()
            .unwrap(),
        "[project]\nkind = \"library\"\n"
    );
}

#[test]
fn should_leave_out_a_package_a_dev_glob_matches() {
    let fixture = create_workspace();

    let outcome = Initializer::run(
        &fixture.reman(),
        fixture.root(),
        &create_options(&["**/fixtures"], &[]),
    )
    .unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/fixtures/reman.toml"))
            .unwrap(),
        None
    );
}

#[test]
fn should_give_the_kind_of_the_first_matching_pattern() {
    let fixture = create_workspace();

    let outcome = Initializer::run(
        &fixture.reman(),
        fixture.root(),
        &create_options(&[], &[(Kind::Library, "cli"), (Kind::App, "rs/*")]),
    )
    .unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/cli/reman.toml"))
            .unwrap()
            .unwrap(),
        "[project]\nkind = \"library\"\n"
    );
}

#[test]
fn should_write_the_repository_file_with_its_defaults() {
    let fixture = Fixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();

    let outcome =
        Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("reman.toml"))
            .unwrap()
            .unwrap(),
        "[repository]\nmemory = \"owner/name\"\ntag = \"{name}/v{version}\"\nchanges = \".changes\"\n"
    );
}

#[test]
fn should_write_an_empty_changelog_for_each_project_without_one() {
    let fixture = create_workspace();

    let outcome =
        Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("rs/core/CHANGELOG.md"))
            .unwrap()
            .unwrap(),
        "# core\n"
    );
}

#[test]
fn should_leave_an_existing_changelog_as_it_is() {
    let fixture = create_workspace();

    fixture.write_file("rs/core/CHANGELOG.md", "# core\n\n## 0.1.0\n");

    let outcome =
        Initializer::run(&fixture.reman(), fixture.root(), &create_options(&[], &[])).unwrap();

    assert!(
        !outcome
            .edits
            .paths()
            .any(|path| path == Path::new("rs/core/CHANGELOG.md"))
    );
}
