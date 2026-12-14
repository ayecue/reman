use reman_es_core::Scope;

use crate::support::RepositoryFixture;

#[test]
fn should_link_a_cargo_path_dependency() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_crate("rs", "core", &[], Some("library"))
        .write_crate("rs", "app", &["core"], Some("app"));

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_edges(&repository, Scope::Normal),
        ["rs/app -> rs/core"]
    );
}

#[test]
fn should_link_a_dev_dependency_for_tests_only() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_crate("rs", "test-support", &[], None)
        .write_file(
            "rs/core/Cargo.toml",
            "[package]\nname = \"core\"\nversion = \"0.1.0\"\n\n[dev-dependencies]\ntest-support = { path = \"../test-support\" }\n",
        )
        .write_file("rs/core/src/lib.rs", "");

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_edges(&repository, Scope::Dev),
        ["rs/core -> rs/test-support"]
    );
}

#[test]
fn should_link_an_env_path_joined_by_concat_to_the_package_it_names() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            ".cargo/config.toml",
            "[env]\nTOOLS = { value = \"rs\", relative = true, force = true }\nTARGET = { value = \"target\", relative = true }\n",
        )
        .write_cargo_workspace("rs")
        .write_crate("rs", "tool", &[], Some("app"))
        .write_crate("rs", "core", &[], Some("library"))
        .write_file(
            "rs/core/src/lib.rs",
            "const TOOL: &str = concat!(env!(\"TOOLS\"), \"/tool/src\");\nconst OUT: &str = env!(\"TARGET\");\n",
        );

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_edges(&repository, Scope::Normal),
        ["rs/core -> rs/tool"]
    );
    assert!(
        repository.inputs.is_empty(),
        "build output is no input: {:?}",
        repository.inputs
    );
}

#[test]
fn should_refuse_workspace_members_that_are_not_a_list_of_strings() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("rs/Cargo.toml", "[workspace]\nmembers = [\"core\", 1]\n")
        .write_file("rs/reman.toml", "[workspace]\nlanguage = \"rust\"\n");

    let error = fixture.reman().load().err().unwrap();

    assert!(
        format!("{error:#}")
            .contains("`rs/Cargo.toml`: `[workspace] members` must be a list of strings"),
        "{error:#}"
    );
}
