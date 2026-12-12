use crate::support::Fixture;

#[test]
fn should_inherit_project_defaults_from_the_workspace_file() {
    let fixture = Fixture::new();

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
    let fixture = Fixture::new();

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
    let fixture = Fixture::new();

    fixture.write_cargo_workspace("rs").write_file(
        "rs/reman.toml",
        "[workspace]\nlanguage = \"rust\"\nlanguages = 1\n",
    );

    let load_result = fixture.reman().load(fixture.root());

    assert!(load_result.is_err());
}

#[test]
fn should_read_a_workspace_the_root_file_declares() {
    let fixture = Fixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"rust\"\n\n[tasks.audit]\nsuite = \"lint\"\nrun = \"audit\"\n",
                Fixture::ROOT_FILE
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
fn should_refuse_a_project_in_the_root_file() {
    let fixture = Fixture::new();

    fixture.write_file(
        "reman.toml",
        &format!("{}\n[project]\nkind = \"app\"\n", Fixture::ROOT_FILE),
    );

    let error = format!("{:#}", fixture.reman().load(fixture.root()).err().unwrap());

    assert_eq!(error, "the root reman.toml declares no [project]");
}

#[test]
fn should_label_the_tasks_of_a_workspace_at_the_root_with_a_dot() {
    let fixture = Fixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[workspace]\nlanguage = \"rust\"\n\n[languages.rust.tasks.clippy]\nenabled = false\n",
                Fixture::ROOT_FILE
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
