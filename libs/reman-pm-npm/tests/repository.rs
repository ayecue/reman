use std::path::Path;

use reman_core::init::Initializer;

use crate::support::RepositoryFixture;

#[test]
fn should_read_a_package_without_workspaces_as_its_own_workspace() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"typescript\"\n\n[project]\nkind = \"library\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file("package-lock.json", "{}\n")
        .write_file(
            "package.json",
            "{ \"name\": \"pad\", \"version\": \"1.2.0\" }\n",
        );

    let repository = fixture.repository();

    assert_eq!(
        repository
            .projects()
            .map(|(_, node)| format!(
                "{} {}",
                node.id,
                node.package.version.as_deref().unwrap_or("-")
            ))
            .collect::<Vec<_>>(),
        ["ts/pad 1.2.0"]
    );
}

#[test]
fn should_propose_a_package_at_the_root_as_its_own_workspace() {
    let fixture = RepositoryFixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();
    fixture
        .write_file("package-lock.json", "{}\n")
        .write_file(
            "package.json",
            "{ \"name\": \"pad\", \"version\": \"1.2.0\" }\n",
        )
        .write_file(
            "test/fixture/package.json",
            "{ \"name\": \"fixture\", \"version\": \"0.0.1\" }\n",
        );

    let outcome = Initializer::run(
        &fixture.reman(),
        &RepositoryFixture::create_init_options(&[], &[]),
    )
    .unwrap();
    let root_file = outcome
        .edits
        .read(Path::new("reman.toml"))
        .unwrap()
        .unwrap();

    assert!(
        root_file.contains("\n[project]\nkind = \"library\"\n")
            && root_file.contains("\n[workspace]\nlanguage = \"typescript\"\n"),
        "{root_file}"
    );
    assert_eq!(
        outcome
            .edits
            .read(Path::new("test/fixture/reman.toml"))
            .unwrap(),
        None
    );
}
