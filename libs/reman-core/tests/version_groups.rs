use crate::support::RepositoryFixture;
use crate::support::version_groups::{create_two_languages, write_inherited_versions};

const GROUP: &str = "[version-groups.shared]\nprojects = [\"rs/core\", \"ts/*\"]\n";

#[test]
fn should_release_a_group_across_languages_at_one_version() {
    let fixture = create_two_languages(GROUP, "0.1.0");

    fixture.write_diamond();
    fixture.write_change_file("core", &[("rs/core", "minor")], "Core.");

    let repository = fixture.repository();
    let plan = RepositoryFixture::create_plan(&repository);

    assert_eq!(
        RepositoryFixture::format_versions(&repository, &plan),
        [
            "rs/core 0.1.0 -> 0.2.0",
            "rs/left 0.1.0 -> 0.1.1",
            "rs/right 0.1.0 -> 0.1.1",
            "rs/app 0.1.0 -> 0.1.1",
            "ts/@x/core 0.1.0 -> 0.2.0",
        ]
    );
}

#[test]
fn should_join_every_package_of_a_cargo_workspace_group() {
    let fixture = create_two_languages(GROUP, "0.1.0");

    fixture.write_diamond();
    write_inherited_versions(&fixture);
    fixture.write_release_record().commit().write_change_file(
        "core",
        &[("ts/@x/core", "minor")],
        "Core.",
    );

    let repository = fixture.repository();
    let plan = RepositoryFixture::create_plan(&repository);

    assert_eq!(
        RepositoryFixture::format_versions(&repository, &plan),
        [
            "rs/core 0.1.0 -> 0.2.0",
            "rs/left 0.1.0 -> 0.2.0",
            "rs/right 0.1.0 -> 0.2.0",
            "rs/app 0.1.0 -> 0.2.0",
            "ts/@x/core 0.1.0 -> 0.2.0",
        ]
    );

    RepositoryFixture::apply(&repository);

    assert_eq!(
        (
            fixture.read_file("rs/Cargo.toml"),
            fixture.read_file("ts/core/package.json")
        ),
        (
            "[workspace]\nmembers = [\"*\"]\n\n[workspace.package]\nversion = \"0.2.0\"\n"
                .to_owned(),
            "{\"name\": \"@x/core\", \"version\": \"0.2.0\"}\n".to_owned()
        )
    );
}

#[test]
fn should_refuse_a_group_whose_projects_are_at_different_versions() {
    let fixture = create_two_languages(GROUP, "0.3.0");

    fixture.write_diamond();
    fixture.write_change_file("core", &[("rs/core", "patch")], "Core.");

    let error = RepositoryFixture::prepare(&fixture.repository())
        .err()
        .unwrap();

    assert_eq!(
        error.to_string(),
        "the version group shared has projects at different versions (rs/core 0.1.0, ts/@x/core 0.3.0): give them one version first"
    );
    assert_eq!(
        fixture.read_file("ts/core/package.json"),
        "{\"name\": \"@x/core\", \"version\": \"0.3.0\"}\n"
    );
}

#[test]
fn should_refuse_a_project_in_two_groups_and_a_group_without_projects() {
    let load = |version_groups: &str| {
        let fixture = create_two_languages(version_groups, "0.1.0");

        fixture
            .write_cargo_workspace("rs")
            .write_crate("rs", "core", &[], Some("library"));

        fixture.reman().load().err().unwrap().to_string()
    };

    assert_eq!(
        load(
            "[version-groups.a]\nprojects = [\"rs/*\"]\n\n[version-groups.b]\nprojects = [\"rs/core\"]\n"
        ),
        "rs/core is in the version groups a and b: a project belongs to one"
    );
    assert_eq!(
        load("[version-groups.a]\nprojects = [\"go/*\"]\n"),
        "[version-groups.a] matches no project"
    );
}
