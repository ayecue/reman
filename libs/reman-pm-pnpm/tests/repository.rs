use reman_es_core::Scope;

use crate::support::RepositoryFixture;

#[test]
fn should_link_a_pnpm_link_override_across_workspaces() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("common/pnpm-workspace.yaml", "packages:\n  - '*'\n")
        .write_file("common/reman.toml", "[workspace]\nlanguage = \"typescript\"\n")
        .write_file("common/emitter/package.json", "{ \"name\": \"emitter\", \"version\": \"0.1.0\" }\n")
        .write_file("apps/pnpm-workspace.yaml", "packages:\n  - '*'\noverrides:\n  emitter: link:../common/emitter\n")
        .write_file("apps/reman.toml", "[workspace]\nlanguage = \"typescript\"\n")
        .write_file("apps/site/package.json", "{ \"name\": \"site\", \"version\": \"0.1.0\", \"dependencies\": { \"emitter\": \"^0.1.0\" } }\n");

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_edges(&repository, Scope::Normal),
        ["ts/site -> ts/emitter"]
    );
}

#[test]
fn should_read_a_package_without_a_workspace_file_as_its_own_workspace() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"typescript\"\n\n[project]\nkind = \"library\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file("pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
        .write_file(
            "package.json",
            "{ \"name\": \"pad\", \"version\": \"1.2.0\" }\n",
        );

    let repository = fixture.repository();

    assert_eq!(
        repository
            .projects()
            .map(|(_, node)| node.id.as_str())
            .collect::<Vec<_>>(),
        ["ts/pad"]
    );
    assert_eq!(
        repository.workspaces[0]
            .package_manager
            .as_ref()
            .unwrap()
            .name(),
        "pnpm"
    );
}
