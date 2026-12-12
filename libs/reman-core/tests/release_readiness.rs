use reman_core::check::Check;
use reman_vcs_core::CommitId;

use crate::support::Fixture;
use crate::support::pull_request::{check_release_readiness, create_pull_request_diamond};

const FIX: &str = "run `reman release prepare` in a pull request";

#[test]
fn should_report_a_code_change_pushed_without_a_change_file() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .commit();

    assert_eq!(
        check_release_readiness(&fixture),
        [format!(
            "rs/core changed since its release ({}: rs/core/src/lib.rs) but no change file names it: name it in a pull request (`reman change rs/core:<level>`) and, unless the level is `none`, run `reman release prepare` there",
            CommitId::short(&base)
        )]
    );
}

#[test]
fn should_report_a_pending_change_file_that_raises_versions() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .write_change_file("change", &[("core", "patch")], "Change.")
        .commit();

    assert_eq!(
        check_release_readiness(&fixture),
        [format!(
            ".changes/pending/change.md is pending, but it raises versions: {FIX}"
        )]
    );
    assert_eq!(
        Check::run_before_prepare(&fixture.repository())
            .unwrap()
            .errors,
        Vec::<String>::new()
    );
}

#[test]
fn should_report_a_manifest_version_raised_without_the_record() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_file(
            "rs/core/Cargo.toml",
            "[package]\nname = \"core\"\nversion = \"0.2.0\"\nedition = \"2024\"\n\n[dependencies]\n",
        )
        .commit();

    assert_eq!(
        check_release_readiness(&fixture),
        [format!(
            "rs/core is 0.2.0, but .changes/release.toml records 0.1.0: {FIX}"
        )]
    );
}

#[test]
fn should_report_a_release_written_by_hand() {
    let (fixture, base) = create_pull_request_diamond();
    let record = fixture
        .read(".changes/release.toml")
        .replace("\"rs/core\" = \"0.1.0\"", "\"rs/core\" = \"0.2.0\"");

    fixture
        .write_file(
            "rs/core/Cargo.toml",
            "[package]\nname = \"core\"\nversion = \"0.2.0\"\nedition = \"2024\"\n\n[dependencies]\n",
        )
        .write_file(".changes/release.toml", &record)
        .commit();

    assert_eq!(
        check_release_readiness(&fixture),
        [format!(
            "rs/core is 0.2.0, expected 0.1.0: {} records 0.1.0 and none of the change files consumed since raises it; {FIX}",
            CommitId::short(&base)
        )]
    );
}

#[test]
fn should_report_a_consumed_change_file_without_its_raise() {
    let (fixture, base) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .write_file(
            ".changes/2026-02-02/change.md",
            "---\ncore: patch\n---\n\nChange.\n",
        )
        .commit();

    let raise = |id: &str| {
        format!(
            "{id} is 0.1.0, expected 0.1.1: {} records 0.1.0 and the change files consumed since raise it `patch`; {FIX}",
            CommitId::short(&base)
        )
    };

    assert_eq!(
        check_release_readiness(&fixture),
        [
            raise("rs/app"),
            raise("rs/core"),
            raise("rs/left"),
            raise("rs/right")
        ]
    );
}

#[test]
fn should_accept_a_prepared_main() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .write_change_file("change", &[("core", "patch")], "Change.")
        .commit();
    Fixture::apply(&fixture.repository());

    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());

    fixture.commit();

    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());

    fixture
        .write_file("rs/left/src/lib.rs", "// A comment.\n")
        .write_change_file("comment", &[("left", "none")], "")
        .commit();

    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());
}

#[test]
fn should_accept_a_main_with_only_none_changes() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "// A comment.\n")
        .write_change_file("comment", &[("core", "none")], "")
        .commit();

    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());

    Fixture::apply(&fixture.repository());
    fixture.commit();

    assert!(fixture.exists(".changes/2026-02-02/comment.md"));
    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());
}
