use std::path::Path;

use reman_core::config::Kind;
use reman_core::init::Initializer;

use crate::support::RepositoryFixture;
use crate::support::init::{create_options, create_workspace};

#[test]
fn should_guess_an_app_for_a_package_building_a_program() {
    let fixture = create_workspace();

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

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

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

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

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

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

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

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

    let outcome = Initializer::run(&fixture.reman(), &create_options(&["core"], &[])).unwrap();

    assert_eq!(
        outcome.edits.read(Path::new("rs/core/reman.toml")).unwrap(),
        None
    );
}

#[test]
fn should_run_on_a_repository_without_files() {
    let fixture = RepositoryFixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[]));

    assert!(outcome.is_ok());
}

#[test]
fn should_make_a_project_of_a_package_whatever_its_folder_is_named() {
    let fixture = create_workspace();

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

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

    let outcome =
        Initializer::run(&fixture.reman(), &create_options(&["**/fixtures"], &[])).unwrap();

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
    let fixture = RepositoryFixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("reman.toml"))
            .unwrap()
            .unwrap(),
        "[repository]\nvcs = \"memory\"\nhost = \"memory\"\ntag = \"{name}/v{version}\"\nchanges = \".changes\"\n"
    );
}

#[test]
fn should_write_an_empty_changelog_for_each_project_without_one() {
    let fixture = create_workspace();

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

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

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

    assert!(
        !outcome
            .edits
            .paths()
            .any(|path| path == Path::new("rs/core/CHANGELOG.md"))
    );
}

#[test]
fn should_find_a_single_crate_at_the_root_and_leave_out_the_crates_below_it() {
    let fixture = RepositoryFixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();
    fixture
        .write_file(
            "Cargo.toml",
            "[package]\nname = \"tool\"\nversion = \"0.3.0\"\nedition = \"2024\"\n",
        )
        .write_file("src/main.rs", "fn main() {}\n")
        .write_file(
            "tests/fixtures/sample/Cargo.toml",
            "[package]\nname = \"sample\"\nversion = \"0.1.0\"\n",
        );

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();
    let root_file = outcome
        .edits
        .read(Path::new("reman.toml"))
        .unwrap()
        .unwrap();

    assert!(
        root_file.contains("\n[project]\nkind = \"app\"\n")
            && root_file.contains("\n[workspace]\nlanguage = \"rust\"\n"),
        "{root_file}"
    );
    assert_eq!(
        outcome
            .edits
            .read(Path::new("tests/fixtures/sample/reman.toml"))
            .unwrap(),
        None
    );
    assert!(
        outcome
            .edits
            .read(Path::new(".changes/release.toml"))
            .unwrap()
            .unwrap()
            .contains("\"rs/tool\" = \"0.3.0\"")
    );
}

#[test]
fn should_add_the_workspace_and_project_an_existing_root_file_lacks_and_keep_its_text() {
    let fixture = RepositoryFixture::new();
    let root_file = format!(
        "# Release settings.\n{}\n[tasks.audit]\nrun = \"cargo audit\"\n",
        RepositoryFixture::ROOT_FILE
    );

    fixture
        .write_file("reman.toml", &root_file)
        .write_file(
            "Cargo.toml",
            "[package]\nname = \"tool\"\nversion = \"0.3.0\"\nedition = \"2024\"\n",
        )
        .write_file("src/main.rs", "fn main() {}\n");

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("reman.toml"))
            .unwrap()
            .unwrap(),
        format!("{root_file}\n[workspace]\nlanguage = \"rust\"\n\n[project]\nkind = \"app\"\n")
    );
}

#[test]
fn should_declare_every_workspace_of_a_root_file_with_one_as_workspace_list() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"rust\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file("Cargo.toml", "[workspace]\nmembers = [\"rs/*\"]\n")
        .write_crate("rs", "core", &[], None)
        .write_file("pnpm-workspace.yaml", "packages:\n  - \"ts/*\"\n")
        .write_file(
            "package.json",
            "{ \"name\": \"root\", \"private\": true }\n",
        )
        .write_file(
            "ts/site/package.json",
            "{ \"name\": \"site\", \"version\": \"0.1.0\" }\n",
        );

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("reman.toml"))
            .unwrap()
            .unwrap(),
        format!(
            "{}\n[[workspace]]\nlanguage = \"rust\"\n\n[[workspace]]\nlanguage = \"typescript\"\n",
            RepositoryFixture::ROOT_FILE.trim_start()
        )
    );
}

#[test]
fn should_add_no_workspace_that_reads_the_package_of_a_declared_one() {
    let fixture = RepositoryFixture::new();
    let tool_file = "[workspace]\nlanguage = \"rust\"\n\n[project]\nkind = \"app\"\n";

    fixture
        .write_file("tool/reman.toml", tool_file)
        .write_file(
            "tool/Cargo.toml",
            "[package]\nname = \"tool\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .write_file("tool/src/main.rs", "fn main() {}\n")
        .write_file(
            "tool/package.json",
            "{ \"name\": \"tool\", \"version\": \"0.1.0\" }\n",
        )
        .write_file(
            "tool/package-lock.json",
            "{ \"name\": \"tool\", \"lockfileVersion\": 3, \"packages\": {} }\n",
        );

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("tool/reman.toml"))
            .unwrap()
            .unwrap(),
        tool_file
    );
    assert_eq!(
        outcome.report,
        "No workspace added that reads the packages of another, review: tool (typescript)\n"
    );
}

#[test]
fn should_add_no_workspace_for_a_package_a_declared_workspace_above_reads() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "tests/fixtures/reman.toml",
            "[workspace]\nlanguage = \"dotnet\"\ndevelopment = true\n",
        )
        .write_file(
            "tests/fixtures/minors/Minors.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><Version>0.1.0</Version></PropertyGroup></Project>\n",
        );

    let outcome = Initializer::run(&fixture.reman(), &create_options(&[], &[])).unwrap();

    assert_eq!(
        outcome
            .edits
            .read(Path::new("tests/fixtures/minors/reman.toml"))
            .unwrap(),
        None
    );
    assert_eq!(
        outcome.report,
        "No [project] (development only), review: dotnet/Minors\n"
    );
}
