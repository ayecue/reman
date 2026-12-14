use super::RepositoryFixture;

/// The diamond and a pnpm workspace `ts` with `@x/core` at `version`, in the root file's `[version-groups]`.
pub fn create_two_languages(version_groups: &str, version: &str) -> RepositoryFixture {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!("{}\n{version_groups}", RepositoryFixture::ROOT_FILE),
        )
        .write_file("ts/pnpm-workspace.yaml", "packages:\n  - \"*\"\n")
        .write_file("ts/reman.toml", "[workspace]\nlanguage = \"typescript\"\n")
        .write_file(
            "ts/core/package.json",
            &format!("{{\"name\": \"@x/core\", \"version\": \"{version}\"}}\n"),
        )
        .write_file("ts/core/reman.toml", "[project]\nkind = \"library\"\n")
        .write_file("ts/core/CHANGELOG.md", "# @x/core\n");

    fixture
}

pub fn write_inherited_versions(fixture: &RepositoryFixture) {
    for (name, dependencies) in [
        ("core", ""),
        ("left", "core = { path = \"../core\" }\n"),
        ("right", "core = { path = \"../core\" }\n"),
        (
            "app",
            "left = { path = \"../left\" }\nright = { path = \"../right\" }\n",
        ),
    ] {
        fixture.write_file(
            &format!("rs/{name}/Cargo.toml"),
            &format!(
                "[package]\nname = \"{name}\"\nversion.workspace = true\nedition = \"2024\"\n\n[dependencies]\n{dependencies}"
            ),
        );
    }
}
