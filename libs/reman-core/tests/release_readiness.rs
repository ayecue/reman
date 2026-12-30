use reman_core::check::Check;
use reman_core::checkout::CommitId;

use crate::support::RepositoryFixture;
use crate::support::pull_request::{
    check_release_readiness, create_pull_request_diamond, write_version_group,
};
use crate::support::version_groups::write_inherited_versions;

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
        .read_file(".changes/release.toml")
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
    RepositoryFixture::apply(&fixture.repository());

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

    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    assert!(fixture.exists(".changes/2026-02-02/comment.md"));
    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());
}

#[test]
fn should_accept_a_consumed_change_file_that_names_a_removed_package() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_file(
            ".changes/2026-01-02/removed.md",
            "---\nrs/removed: patch\n---\n\nA package removed since.\n",
        )
        .commit();

    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());
}

#[test]
fn should_report_a_pending_change_file_that_names_an_unknown_package() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_change_file("unknown", &[("rs/removed", "patch")], "Unknown.")
        .commit();

    assert_eq!(
        Check::run_before_prepare(&fixture.repository())
            .unwrap()
            .errors,
        [".changes/pending/unknown.md: no package is `rs/removed`"]
    );
}

#[test]
fn should_accept_a_release_that_adds_a_project_to_a_version_group() {
    let fixture = RepositoryFixture::new();

    fixture.write_pull_request_root_file().write_diamond();
    write_inherited_versions(&fixture);
    fixture.commit();
    fixture
        .write_crate("rs", "extra", &[], Some("library"))
        .write_file(
            "rs/extra/Cargo.toml",
            "[package]\nname = \"extra\"\nversion.workspace = true\nedition = \"2024\"\n",
        )
        .write_change_file("extra", &[("core", "major"), ("extra", "major")], "Extra.")
        .commit();
    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    assert_eq!(
        fixture.read_file("rs/Cargo.toml"),
        "[workspace]\nmembers = [\"*\"]\n\n[workspace.package]\nversion = \"1.0.0\"\n"
    );
    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());
}

#[test]
fn should_accept_a_release_of_a_version_group_removed_since() {
    let (fixture, _) = create_pull_request_diamond();
    let root_file = fixture.read_file("reman.toml");

    write_version_group(&fixture, &["rs/*"]);
    fixture
        .commit()
        .write_change_file("left", &[("left", "patch")], "Left.")
        .commit();
    RepositoryFixture::apply(&fixture.repository());
    fixture
        .commit()
        .write_file("reman.toml", &root_file)
        .commit();

    assert!(
        fixture
            .read_file("rs/core/Cargo.toml")
            .contains("version = \"0.1.1\"")
    );
    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());

    fixture
        .write_change_file("app", &[("app", "patch")], "App.")
        .commit();
    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());

    fixture
        .write_file("rs/core/CHANGELOG.md", "# core\n")
        .write_change_file("changelog", &[("core", "none")], "")
        .commit();

    assert_eq!(
        check_release_readiness(&fixture),
        ["rs/core/CHANGELOG.md has no section for rs/core 0.1.1: run `reman release prepare`"]
    );
}

#[test]
fn should_accept_a_release_before_its_projects_joined_a_version_group() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_crate("rs", "extra", &[], Some("library"))
        .write_change_file("extra", &[("extra", "none")], "")
        .commit();
    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    for name in ["core", "extra"] {
        fixture
            .write_change_file(name, &[(name, "patch")], "Change.")
            .commit();
        RepositoryFixture::apply(&fixture.repository());
        fixture.commit();
    }

    write_version_group(&fixture, &["rs/*"]);
    fixture.commit();

    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());
}

#[test]
fn should_accept_a_release_before_a_dependency_was_added() {
    let (fixture, _) = create_pull_request_diamond();

    fixture
        .write_crate("rs", "extra", &[], Some("library"))
        .write_change_file("extra", &[("extra", "none")], "")
        .commit();
    RepositoryFixture::apply(&fixture.repository());
    fixture
        .commit()
        .write_change_file("left", &[("left", "patch")], "Left.")
        .commit();
    RepositoryFixture::apply(&fixture.repository());
    fixture
        .commit()
        .write_file(
            "rs/right/Cargo.toml",
            "[package]\nname = \"right\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\ncore = { path = \"../core\" }\nleft = { path = \"../left\" }\n",
        )
        .write_change_file("right", &[("right", "none")], "")
        .commit();

    assert_eq!(check_release_readiness(&fixture), Vec::<String>::new());
}

#[test]
fn should_report_a_release_written_by_hand_after_its_version_group_was_removed() {
    let (fixture, _) = create_pull_request_diamond();
    let root_file = fixture.read_file("reman.toml");

    write_version_group(&fixture, &["rs/left", "rs/right"]);
    fixture
        .write_change_file("left", &[("left", "patch")], "Left.")
        .commit();

    let base = fixture.head();

    RepositoryFixture::apply(&fixture.repository());

    let record = fixture
        .read_file(".changes/release.toml")
        .replace("\"rs/core\" = \"0.1.0\"", "\"rs/core\" = \"0.2.0\"");
    let manifest = fixture
        .read_file("rs/core/Cargo.toml")
        .replace("0.1.0", "0.2.0");

    fixture
        .write_file(".changes/release.toml", &record)
        .write_file("rs/core/Cargo.toml", &manifest)
        .commit()
        .write_file("reman.toml", &root_file)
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
fn should_report_the_versions_of_a_release_whose_configuration_is_unreadable() {
    let (fixture, _) = create_pull_request_diamond();
    let root_file = fixture.read_file("reman.toml");

    write_version_group(&fixture, &["rs/*"]);
    fixture
        .write_change_file("left", &[("left", "patch")], "Left.")
        .commit();

    let base = fixture.head();

    RepositoryFixture::apply(&fixture.repository());
    fixture
        .write_file("reman.toml", &format!("{root_file}\n[removed-table]\n"))
        .commit()
        .write_file("reman.toml", &root_file)
        .commit();

    let report = Check::run(&fixture.repository(), None).unwrap();
    let raise = |id: &str| {
        format!(
            "{id} is 0.1.1, expected 0.1.0: {} records 0.1.0 and none of the change files consumed since raises it; {FIX}",
            CommitId::short(&base)
        )
    };
    let note = format!(
        "planning the releases since {} with their own version groups and dependencies failed, so the current ones apply: ",
        CommitId::short(&base)
    );

    assert_eq!(report.errors, [raise("rs/core"), raise("rs/right")]);
    assert!(
        report.notes.iter().any(|text| text.starts_with(&note)),
        "{:?}",
        report.notes
    );
}
