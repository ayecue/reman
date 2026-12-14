use crate::support::RepositoryFixture;

#[test]
fn should_replace_only_the_top_level_package_json_version() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("ts/pnpm-workspace.yaml", "packages:\n  - '*'\n")
        .write_file("ts/reman.toml", "[workspace]\nlanguage = \"typescript\"\n")
        .write_file("ts/site/package.json", "{\n  \"name\": \"site\",\n  \"version\": \"1.0.0\",\n  \"engines\": { \"version\": \"1.0.0\" }\n}\n")
        .write_file("ts/site/reman.toml", "[project]\nkind = \"site\"\n")
        .write_release_record()
        .commit()
        .write_change_file("site", &[("site", "minor")], "Site.");
    RepositoryFixture::apply(&fixture.repository());

    let manifest = fixture.read_file("ts/site/package.json");

    assert_eq!(
        manifest,
        "{\n  \"name\": \"site\",\n  \"version\": \"1.1.0\",\n  \"engines\": { \"version\": \"1.0.0\" }\n}\n"
    );
}
