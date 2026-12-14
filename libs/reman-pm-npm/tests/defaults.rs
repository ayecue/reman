use reman_core::tasks::Mode;
use reman_es_core::Scope;

use crate::support::RepositoryFixture;

#[test]
fn should_run_a_package_script_through_the_package_manager_of_the_workspace() {
    let commands = [
        (
            "pnpm-workspace.yaml",
            "packages:\n  - '*'\n",
            "{ \"name\": \"root\" }\n",
        ),
        (
            "package-lock.json",
            "{}\n",
            "{ \"name\": \"root\", \"workspaces\": [\"*\"] }\n",
        ),
    ]
    .map(|(file, text, manifest)| {
        let fixture = RepositoryFixture::new();

        fixture
            .write_file(&format!("ts/{file}"), text)
            .write_file("ts/package.json", manifest)
            .write_file("ts/reman.toml", "[workspace]\nlanguage = \"typescript\"\n")
            .write_file(
                "ts/site/package.json",
                "{ \"name\": \"site\", \"version\": \"1.0.0\" }\n",
            );

        RepositoryFixture::select_commands(
            &fixture.repository(),
            Mode::Run,
            &["build"],
            Some(&["site"]),
        )
    });

    assert_eq!(
        commands,
        [
            ["ts: pnpm --filter site run --if-present build"],
            ["ts: npm run --if-present --workspace=site build"]
        ]
    );
}

#[test]
fn should_refuse_a_workspace_two_package_managers_detect() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("ts/pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
        .write_file("ts/package-lock.json", "{}\n")
        .write_file("ts/reman.toml", "[workspace]\nlanguage = \"typescript\"\n");

    let error = fixture.reman().load().err().unwrap().to_string();

    assert_eq!(
        error,
        "ts is a workspace of both npm and pnpm: set `package-manager` in [languages.typescript]"
    );
}

#[test]
fn should_use_the_configured_package_manager() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}[languages.typescript]\npackage-manager = \"npm\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file("ts/pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
        .write_file("ts/package-lock.json", "{}\n")
        .write_file("ts/package.json", "{ \"workspaces\": [\"packages/*\"] }\n")
        .write_file("ts/reman.toml", "[workspace]\nlanguage = \"typescript\"\n")
        .write_file("ts/packages/core/package.json", "{ \"name\": \"core\", \"version\": \"1.0.0\" }\n")
        .write_file(
            "ts/packages/site/package.json",
            "{ \"name\": \"site\", \"version\": \"1.0.0\", \"dependencies\": { \"core\": \"^1.0.0\" } }\n",
        );

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_edges(&repository, Scope::Normal),
        ["ts/site -> ts/core"]
    );
}
