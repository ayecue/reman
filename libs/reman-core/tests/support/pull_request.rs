use reman_core::check::Check;

use super::RepositoryFixture;

pub fn create_pull_request_diamond() -> (RepositoryFixture, String) {
    let fixture = RepositoryFixture::new();

    fixture.write_pull_request_root_file().write_diamond();

    let base = fixture.head();

    (fixture, base)
}

/// Adds the group `all` of `projects` to the root file.
pub fn write_version_group(fixture: &RepositoryFixture, projects: &[&str]) {
    fixture.write_file(
        "reman.toml",
        &format!(
            "{}\n[version-groups.all]\nprojects = {projects:?}\n",
            fixture.read_file("reman.toml")
        ),
    );
}

pub fn check(fixture: &RepositoryFixture, base: &str) -> Vec<String> {
    Check::run(&fixture.repository(), Some(base))
        .unwrap()
        .errors
}

pub fn check_release_readiness(fixture: &RepositoryFixture) -> Vec<String> {
    Check::run(&fixture.repository(), None).unwrap().errors
}

pub fn create_adoption_pull_request() -> (RepositoryFixture, String) {
    let fixture = RepositoryFixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();
    fixture
        .write_file("rs/Cargo.toml", "[workspace]\nmembers = [\"core\", \"app\"]\n")
        .write_file(
            "rs/core/Cargo.toml",
            "[package]\nname = \"core\"\nversion = \"0.2.0\"\nedition = \"2024\"\n",
        )
        .write_file("rs/core/src/lib.rs", "")
        .write_file(
            "rs/app/Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.2.0\"\nedition = \"2024\"\n",
        )
        .write_file("rs/app/src/main.rs", "fn main() {}\n")
        .write_file(
            "rs/Cargo.lock",
            "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.2.0\"\n\n[[package]]\nname = \"core\"\nversion = \"0.2.0\"\n",
        )
        .write_file(
            "ts/package.json",
            "{\n  \"name\": \"ts\",\n  \"private\": true,\n  \"workspaces\": [\"pad\"]\n}\n",
        )
        .write_file(
            "ts/pad/package.json",
            "{\n  \"name\": \"pad\",\n  \"version\": \"0.2.0\"\n}\n",
        )
        .write_file(
            "ts/package-lock.json",
            r#"{
  "name": "ts",
  "lockfileVersion": 3,
  "requires": true,
  "packages": {
    "": {
      "name": "ts",
      "workspaces": ["pad"]
    },
    "node_modules/pad": {
      "resolved": "pad",
      "link": true
    },
    "pad": {
      "version": "0.2.0"
    }
  }
}
"#,
        )
        .write_file(
            "dotnet/Core/Core.csproj",
            "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><Version>0.2.0</Version></PropertyGroup></Project>\n",
        );

    let base = fixture.vcs.commit().unwrap();

    fixture
        .write_pull_request_root_file()
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[version-groups.all]\nprojects = [\"rs/*\", \"ts/pad\", \"dotnet/Core\"]\n",
                fixture.read_file("reman.toml")
            ),
        )
        .write_file("rs/reman.toml", "[workspace]\nlanguage = \"rust\"\n")
        .write_file("ts/reman.toml", "[workspace]\nlanguage = \"typescript\"\n")
        .write_file("dotnet/reman.toml", "[workspace]\nlanguage = \"dotnet\"\n");

    for project in ["rs/core", "rs/app", "ts/pad", "dotnet/Core"] {
        fixture
            .write_file(
                &format!("{project}/reman.toml"),
                "[project]\nkind = \"library\"\n",
            )
            .write_file(&format!("{project}/CHANGELOG.md"), "# changelog\n");
    }

    fixture.write_change_file(
        "adoption",
        &[
            ("rs/core", "minor"),
            ("ts/pad", "minor"),
            ("dotnet/Core", "minor"),
        ],
        "Adopt reman.",
    );

    (fixture, base)
}
