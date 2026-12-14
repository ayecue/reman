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
