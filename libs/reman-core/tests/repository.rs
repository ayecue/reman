use crate::support::RepositoryFixture;

#[test]
fn should_inherit_project_defaults_from_the_workspace_file() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_file(
            "rs/reman.toml",
            "[workspace]\nlanguage = \"rust\"\n\n[workspace.project]\nchangelog = \"CHANGES.md\"\n",
        )
        .write_crate("rs", "core", &[], Some("library"));

    let repository = fixture.repository();

    assert_eq!(
        repository.nodes[repository.resolve("core").unwrap()].changelog(),
        std::path::Path::new("rs/core/CHANGES.md")
    );
}

#[test]
fn should_leave_a_package_without_a_file_out_of_the_projects() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_crate("rs", "core", &[], Some("library"))
        .write_crate("rs", "test-support", &[], None);

    let repository = fixture.repository();

    assert_eq!(
        repository
            .projects()
            .map(|(_, node)| node.id.as_str())
            .collect::<Vec<_>>(),
        ["rs/core"]
    );
}

#[test]
fn should_reject_an_unknown_key() {
    let fixture = RepositoryFixture::new();

    fixture.write_cargo_workspace("rs").write_file(
        "rs/reman.toml",
        "[workspace]\nlanguage = \"rust\"\nlanguages = 1\n",
    );

    let load_result = fixture.reman().load();

    assert!(load_result.is_err());
}

#[test]
fn should_read_a_workspace_the_root_file_declares() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"rust\"\n\n[tasks.audit]\nsuite = \"lint\"\nrun = \"audit\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file(
            "Cargo.toml",
            "[workspace]\nmembers = [\"core\", \"app\"]\n\n[workspace.package]\nversion = \"0.1.0\"\n",
        )
        .write_file(
            "core/Cargo.toml",
            "[package]\nname = \"core\"\nversion.workspace = true\nedition = \"2024\"\n",
        )
        .write_file(
            "app/Cargo.toml",
            "[package]\nname = \"app\"\nversion.workspace = true\nedition = \"2024\"\n\n[dependencies]\ncore = { path = \"../core\" }\n",
        )
        .write_file("app/reman.toml", "[project]\nkind = \"app\"\n");

    let repository = fixture.repository();

    assert_eq!(
        repository
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node.is_project()))
            .collect::<Vec<_>>(),
        [("rs/app", true), ("rs/core", false)]
    );
    assert_eq!(repository.workspaces[0].path, std::path::Path::new(""));
    assert!(repository.workspaces[0].tasks.is_empty());
    assert!(repository.tasks.contains_key("audit"));
}

#[test]
fn should_read_the_project_of_a_single_crate_from_the_root_file() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"rust\"\n\n[project]\nkind = \"app\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file(
            "Cargo.toml",
            "[package]\nname = \"tool\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .write_file("src/main.rs", "fn main() {}\n");

    let repository = fixture.repository();
    let node = &repository.nodes[repository.resolve("tool").unwrap()];

    assert_eq!(
        (node.id.as_str(), node.is_release_target(), node.changelog()),
        ("rs/tool", true, std::path::PathBuf::from("CHANGELOG.md"))
    );
    assert!(repository.problems.is_empty());
}

#[test]
fn should_report_a_project_in_the_root_file_without_a_package_at_the_root() {
    let fixture = RepositoryFixture::new();

    fixture.write_file(
        "reman.toml",
        &format!(
            "{}\n[project]\nkind = \"app\"\n",
            RepositoryFixture::ROOT_FILE
        ),
    );

    assert_eq!(
        fixture
            .repository()
            .problems
            .iter()
            .map(|problem| problem.message.as_str())
            .collect::<Vec<_>>(),
        ["reman.toml: a [project] outside every [workspace]"]
    );
}

#[test]
fn should_label_the_tasks_of_a_workspace_at_the_root_with_a_dot() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"rust\"\n\n[languages.rust.tasks.clippy]\nenabled = false\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file("Cargo.toml", "[workspace]\nmembers = []\n");

    let suites = ["lint".to_owned()];
    let steps = reman_core::tasks::Selection {
        mode: reman_core::tasks::Mode::Run,
        suites: &suites,
        tasks: &[],
        languages: &[],
        coverage: None,
    }
    .steps(&fixture.repository())
    .unwrap();

    assert_eq!(
        steps
            .iter()
            .map(|step| step.label.as_str())
            .collect::<Vec<_>>(),
        [".: rustfmt"]
    );
}

#[test]
fn should_read_the_workspaces_of_two_languages_in_one_folder() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[[workspace]]\nlanguage = \"rust\"\n\n[[workspace]]\nlanguage = \"typescript\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file("Cargo.toml", "[workspace]\nmembers = [\"rs/*\"]\n")
        .write_file(
            "rs/core/Cargo.toml",
            "[package]\nname = \"core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .write_file("pnpm-workspace.yaml", "packages:\n  - \"ts/*\"\n")
        .write_file("package.json", "{\"name\": \"root\", \"private\": true}\n")
        .write_file(
            "ts/core/package.json",
            "{\"name\": \"@x/core\", \"version\": \"0.1.0\"}\n",
        );

    let repository = fixture.repository();

    assert_eq!(
        repository
            .nodes
            .iter()
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>(),
        ["rs/core", "ts/@x/core"]
    );

    fixture.write_file(
        "reman.toml",
        &format!(
            "{}\n[[workspace]]\nlanguage = \"rust\"\n\n[[workspace]]\nlanguage = \"rust\"\n",
            RepositoryFixture::ROOT_FILE
        ),
    );

    assert_eq!(
        fixture.reman().load().err().unwrap().to_string(),
        "reman.toml: two workspaces of the language rust"
    );
}

#[test]
fn should_name_the_root_workspace_with_a_dot() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"rust\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file("Cargo.toml", "[workspace]\nmembers = []\n")
        .write_file("stray/reman.toml", "[project]\nkind = \"library\"\n");

    assert_eq!(
        fixture
            .repository()
            .problems
            .iter()
            .map(|problem| problem.message.as_str())
            .collect::<Vec<_>>(),
        ["stray/reman.toml: the rust workspace . has no package in this folder"]
    );
}

#[test]
fn should_show_a_default_setting_as_reman_s_default() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_crate("rs", "core", &[], Some("library"));

    let repository = fixture.repository();
    let view = reman_core::show::ProjectView {
        repository: &repository,
        node: repository.resolve("core").unwrap(),
    }
    .to_string();

    assert!(
        view.contains("  changelog   rs/core/CHANGELOG.md  (reman's default)\n"),
        "{view}"
    );
}

#[test]
fn should_name_both_workspaces_that_read_one_package() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[[workspace]]\nlanguage = \"rust\"\n\n[[workspace]]\nlanguage = \"typescript\"\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_file(
            "Cargo.toml",
            "[package]\nname = \"tool\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .write_file("src/main.rs", "fn main() {}\n")
        .write_file(
            "package.json",
            "{ \"name\": \"tool\", \"version\": \"0.1.0\" }\n",
        )
        .write_file(
            "package-lock.json",
            "{ \"name\": \"tool\", \"lockfileVersion\": 3, \"packages\": {} }\n",
        );

    let error = fixture.reman().load().err().unwrap();

    assert_eq!(
        format!("{error:#}"),
        ". is a package of both the rust workspace . and the typescript workspace ."
    );
}
