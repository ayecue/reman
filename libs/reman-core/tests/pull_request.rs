use reman_core::check::Check;
use reman_core::checkout::CommitId;

use crate::support::RepositoryFixture;
use crate::support::pull_request::{
    check, create_adoption_pull_request, create_pull_request_diamond,
};

#[test]
fn should_report_the_versions_of_a_pull_request_that_did_not_prepare_its_release() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .write_change_file("change", &[("core", "patch")], "Change.")
        .commit();

    let raise = |id: &str| {
        format!(
            "{id} is 0.1.0, expected 0.1.1: {base} records 0.1.0 and the branch's changes raise it `patch`; run `reman release prepare` on top of {base}"
        )
    };

    assert_eq!(
        check(&fixture, &base),
        [
            ".changes/pending/change.md is pending, but it raises versions: run `reman release prepare` in a pull request".to_owned(),
            raise("rs/app"),
            raise("rs/core"),
            raise("rs/left"),
            raise("rs/right"),
        ]
    );
}

#[test]
fn should_accept_a_pull_request_that_prepared_its_release() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .write_change_file("change", &[("core", "patch")], "Change.");
    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    assert_eq!(check(&fixture, &base), Vec::<String>::new());
    assert!(fixture.exists(".changes/2026-02-02/change.md"));
}

#[test]
fn should_report_a_raise_that_another_merged_pull_request_made_stale() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/a.rs", "")
        .write_change_file("a", &[("core", "patch")], "A.");
    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    let main_head = fixture.head();

    fixture
        .write_file("rs/core/src/b.rs", "")
        .write_file(".changes/2026-02-02/b.md", "---\ncore: patch\n---\n\nB.\n")
        .commit();

    let stale = |id: &str| {
        format!(
            "{id} is 0.1.1, expected 0.1.2: {main_head} records 0.1.1 and the branch's changes raise it `patch`; run `reman release prepare` on top of {main_head}"
        )
    };

    assert_eq!(
        check(&fixture, &main_head),
        [
            stale("rs/app"),
            stale("rs/core"),
            stale("rs/left"),
            stale("rs/right")
        ]
    );

    std::fs::remove_file(fixture.root().join(".changes/2026-02-02/b.md")).unwrap();
    fixture.write_change_file("b", &[("core", "patch")], "B.");
    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    assert_eq!(check(&fixture, &main_head), Vec::<String>::new());
    assert!(
        fixture
            .read_file("rs/core/Cargo.toml")
            .contains("version = \"0.1.2\"")
    );
}

#[test]
fn should_accept_a_pull_request_whose_changes_need_no_release() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "// A comment.\n")
        .write_change_file("comment", &[("core", "none")], "")
        .commit();

    assert_eq!(check(&fixture, &base), Vec::<String>::new());
}

#[test]
fn should_accept_a_pull_request_that_changes_no_project() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file("notes.txt", "Notes.\n")
        .write_file("rs/core/tests/main.rs", "")
        .commit();

    let report = Check::run(&fixture.repository(), Some(&base)).unwrap();

    assert_eq!(report.errors, Vec::<String>::new());
    assert_eq!(
        report.notes,
        ["1 changed file(s) belong to no package: notes.txt"]
    );
}

#[test]
fn should_report_a_version_raise_no_change_makes() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file(
            "rs/core/Cargo.toml",
            "[package]\nname = \"core\"\nversion = \"0.2.0\"\nedition = \"2024\"\n\n[dependencies]\n",
        )
        .write_change_file("version", &[("core", "none")], "")
        .commit();

    assert_eq!(
        check(&fixture, &base),
        [format!(
            "rs/core is 0.2.0, expected 0.1.0: {base} records 0.1.0 and none of the branch's changes raises it; run `reman release prepare` on top of {base}"
        )]
    );
}

#[test]
fn should_report_a_raised_dependent_whose_own_files_changed_without_a_change() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .write_file("rs/left/src/lib.rs", "pub fn change() {}\n")
        .write_change_file("change", &[("core", "patch")], "Change.");
    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    assert_eq!(
        check(&fixture, &base),
        [format!(
            "rs/left changed since {} (rs/left/src/lib.rs) but no change file names it (`reman change rs/left:<level>`, `none` if it needs no release)",
            CommitId::short(&base)
        )]
    );
}

#[test]
fn should_report_a_raise_without_its_changelog_section() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .write_change_file("change", &[("core", "patch")], "Change.");
    RepositoryFixture::apply(&fixture.repository());
    fixture
        .write_file("rs/core/CHANGELOG.md", "# core\n")
        .commit();

    assert_eq!(
        check(&fixture, &base),
        ["rs/core/CHANGELOG.md has no section for rs/core 0.1.1: run `reman release prepare`"]
    );
}

#[test]
fn should_accept_a_pull_request_that_adopts_reman_and_prepares_its_first_release() {
    let (fixture, base) = create_adoption_pull_request();

    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    assert_eq!(
        [
            "rs/core/Cargo.toml",
            "rs/app/Cargo.toml",
            "rs/Cargo.lock",
            "ts/pad/package.json",
            "dotnet/Core/Core.csproj",
        ]
        .map(|path| fixture.read_file(path).matches("0.3.0").count()),
        [1, 1, 2, 1, 1]
    );
    assert_eq!(check(&fixture, &base), Vec::<String>::new());
}

#[test]
fn should_report_a_pull_request_that_adopts_reman_without_preparing_its_release() {
    let (fixture, base) = create_adoption_pull_request();

    fixture.commit();

    let raise = |id: &str| {
        format!(
            "{id} is 0.2.0, expected 0.3.0: the manifests of {base}, which has no release record, give 0.2.0 and the branch's changes raise it `minor`; run `reman release prepare` on top of {base}"
        )
    };

    assert_eq!(
        check(&fixture, &base),
        [
            ".changes/pending/adoption.md is pending, but it raises versions: run `reman release prepare` in a pull request".to_owned(),
            raise("dotnet/Core"),
            raise("rs/app"),
            raise("rs/core"),
            raise("ts/pad"),
        ]
    );
}
