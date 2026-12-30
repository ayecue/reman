use std::path::PathBuf;

use reman_core::check::Check;
use reman_es_core::{Ecosystem, VersionChange};
use reman_es_rust::Rust;

use crate::support::RepositoryFixture;
use crate::support::release::{
    WriteCounter, create_version_group_workspace, write_version_group_crate,
};

const ALL_MINOR: &[(&str, &str)] = &[
    ("core", "minor"),
    ("left", "minor"),
    ("right", "minor"),
    ("app", "minor"),
];

#[test]
fn should_write_a_crate_s_own_version_into_its_manifest() {
    let fixture = RepositoryFixture::create_diamond();

    fixture.write_change_file("core", &[("core", "minor")], "Core.");
    RepositoryFixture::apply(&fixture.repository());

    let manifest = fixture.read_file("rs/core/Cargo.toml");

    assert!(manifest.contains("\nversion = \"0.2.0\"\n"), "{manifest}");
}

#[test]
fn should_write_a_new_version_into_the_lock_file() {
    let fixture = RepositoryFixture::create_diamond();

    fixture.write_file(
        "rs/Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"core\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"left\"\nversion = \"0.1.0\"\ndependencies = [\n \"core\",\n]\n",
    );
    fixture
        .commit()
        .write_change_file("core", &[("core", "minor")], "Core.");
    RepositoryFixture::apply(&fixture.repository());

    let lock = fixture.read_file("rs/Cargo.lock");

    assert!(
        lock.contains("name = \"core\"\nversion = \"0.2.0\""),
        "{lock}"
    );
}

#[test]
fn should_write_an_inherited_version_once_into_the_workspace_package() {
    let fixture = create_version_group_workspace();

    fixture.write_change_file("all", ALL_MINOR, "All.");
    RepositoryFixture::apply(&fixture.repository());

    let workspace = fixture.read_file("rs/Cargo.toml");
    let lock = fixture.read_file("rs/Cargo.lock");

    assert!(
        workspace.contains("[workspace.package]\nversion = \"0.2.0\"\n"),
        "{workspace}"
    );
    assert!(
        fixture
            .read_file("rs/core/Cargo.toml")
            .contains("version.workspace = true"),
        "the crate keeps inheriting"
    );
    assert_eq!(lock.matches("version = \"0.2.0\"").count(), 5, "{lock}");
}

#[test]
fn should_keep_the_style_of_each_workspace_dependency_requirement() {
    let fixture = create_version_group_workspace();

    fixture.write_change_file("all", ALL_MINOR, "All.");
    RepositoryFixture::apply(&fixture.repository());

    let workspace = fixture.read_file("rs/Cargo.toml");

    for line in [
        "core = { path = \"core\", version = \"0.2.0\" }",
        "left = { path = \"left\", version = \"=0.2.0\" }",
        "right = { version = \"^0.2.0\", path = \"right\" }",
        "app = { path = \"app\", version = \"0.2\" }",
    ] {
        assert!(workspace.contains(line), "{line}\n{workspace}");
    }
}

#[test]
fn should_write_the_requirement_of_a_crate_s_path_dependency() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_crate("rs", "core", &[], Some("library"))
        .write_file(
            "rs/app/Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ncore = { path = \"../core\", version = \"~0.1.0\" }\n\n[target.'cfg(unix)'.dev-dependencies.core]\npath = \"../core\"\nversion = \">=0.1.0, <0.3.0\"\n",
        )
        .write_file("rs/app/src/lib.rs", "")
        .write_release_record()
        .commit()
        .write_change_file("core", &[("core", "minor")], "Core.");
    RepositoryFixture::apply(&fixture.repository());

    let manifest = fixture.read_file("rs/app/Cargo.toml");

    assert!(
        manifest.contains("core = { path = \"../core\", version = \"~0.2.0\" }"),
        "{manifest}"
    );
    assert!(
        manifest.contains("version = \">=0.1.0, <0.3.0\""),
        "a range accepting the version stays: {manifest}"
    );
}

#[test]
fn should_write_inheriting_and_own_versions_of_one_workspace() {
    let fixture = create_version_group_workspace();

    fixture
        .write_file(
            "rs/tool/Cargo.toml",
            "[package]\nname = \"tool\"\nversion = \"1.4.0\"\n\n[dependencies]\ncore = { path = \"../core\", version = \"0.1.0\" }\n",
        )
        .write_file("rs/tool/src/lib.rs", "")
        .write_file("rs/tool/reman.toml", "[project]\nkind = \"library\"\n")
        .write_file("rs/tool/CHANGELOG.md", "# tool\n")
        .write_release_record()
        .commit()
        .write_change_file("all", ALL_MINOR, "All.");

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_versions(
            &repository,
            &RepositoryFixture::create_plan(&repository)
        ),
        [
            "rs/core 0.1.0 -> 0.2.0",
            "rs/left 0.1.0 -> 0.2.0",
            "rs/right 0.1.0 -> 0.2.0",
            "rs/app 0.1.0 -> 0.2.0",
            "rs/tool 1.4.0 -> 1.4.1",
        ]
    );

    RepositoryFixture::apply(&repository);

    let tool = fixture.read_file("rs/tool/Cargo.toml");

    assert!(tool.contains("\nversion = \"1.4.1\"\n"), "{tool}");
    assert!(tool.contains("version = \"0.2.0\" }"), "{tool}");
    assert!(
        fixture
            .read_file("rs/Cargo.toml")
            .contains("version = \"0.2.0\"\n\n[workspace.dependencies]")
    );
}

#[test]
fn should_raise_every_inheriting_crate_to_the_group_s_highest_level() {
    let fixture = create_version_group_workspace();

    write_version_group_crate(&fixture, "extra", &[], true);
    fixture.write_release_record().commit().write_change_file(
        "core",
        &[("core", "minor"), ("left", "patch")],
        "Core.",
    );

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_versions(
            &repository,
            &RepositoryFixture::create_plan(&repository)
        ),
        [
            "rs/core 0.1.0 -> 0.2.0",
            "rs/extra 0.1.0 -> 0.2.0",
            "rs/left 0.1.0 -> 0.2.0",
            "rs/right 0.1.0 -> 0.2.0",
            "rs/app 0.1.0 -> 0.2.0",
        ]
    );
    assert_eq!(
        Check::run(&repository, None).unwrap().errors,
        Vec::<String>::new()
    );

    RepositoryFixture::apply(&repository);

    assert!(
        fixture
            .read_file("rs/Cargo.toml")
            .contains("[workspace.package]\nversion = \"0.2.0\"\n")
    );
    assert!(
        fixture
            .read_file("rs/extra/CHANGELOG.md")
            .contains("\n\nNo changes in this package.\n"),
        "{}",
        fixture.read_file("rs/extra/CHANGELOG.md")
    );
}

#[test]
fn should_not_release_a_group_named_none() {
    let fixture = create_version_group_workspace();

    fixture.write_change_file("core", &[("core", "none")], "Packaging.");

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_versions(
            &repository,
            &RepositoryFixture::create_plan(&repository)
        ),
        Vec::<String>::new()
    );
}

#[test]
fn should_write_each_manifest_of_a_workspace_once() {
    let fixture = create_version_group_workspace();
    let repository = fixture.repository();
    let workspaces = [PathBuf::from("rs")];
    let changes = repository
        .nodes
        .iter()
        .map(|node| VersionChange {
            package: &node.package,
            previous: "0.1.0",
            version: "0.2.0",
            workspaces: &workspaces,
        })
        .collect::<Vec<_>>();
    let mut editor = WriteCounter::new(fixture.root());

    Rust.version_scheme()
        .write_versions(&changes, &mut editor)
        .unwrap();

    assert_eq!(
        editor.write_counts.into_iter().collect::<Vec<_>>(),
        [(PathBuf::from("rs/Cargo.toml"), 1)]
    );
}

#[test]
fn should_check_the_group_raise_of_a_pull_request() {
    let fixture = create_version_group_workspace();

    fixture.write_pull_request_root_file().commit();

    let base = fixture.head();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn change() {}\n")
        .write_change_file("core", &[("core", "minor")], "Core.")
        .commit();

    let raise = |id: &str| {
        format!(
            "{id} is 0.1.0, expected 0.2.0: {base} records 0.1.0 and the branch's changes raise it `minor`; run `reman release prepare` on top of {base}"
        )
    };
    let errors = Check::run(&fixture.repository(), Some(&base))
        .unwrap()
        .errors;

    assert_eq!(
        errors,
        [
            ".changes/pending/core.md is pending, but it raises versions: run `reman release prepare` in a pull request".to_owned(),
            raise("rs/app"),
            raise("rs/core"),
            raise("rs/left"),
            raise("rs/right"),
        ]
    );

    RepositoryFixture::apply(&fixture.repository());
    fixture.commit();

    assert_eq!(
        Check::run(&fixture.repository(), Some(&base))
            .unwrap()
            .errors,
        Vec::<String>::new()
    );
    assert!(
        fixture
            .read_file("rs/Cargo.lock")
            .contains("name = \"tests\"\nversion = \"0.2.0\"")
    );
}
