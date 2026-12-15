use reman_core::check::Check;
use reman_core::diff::Diff;

use crate::support::RepositoryFixture;
use crate::support::release::{apply, create_diamond};

#[test]
fn should_report_a_changed_project_no_change_file_names() {
    let fixture = create_diamond();

    fixture.write_file("rs/core/src/lib.rs", "pub fn change() {}\n");

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
}

#[test]
fn should_accept_a_changed_project_named_none() {
    let fixture = create_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "// A comment.\n")
        .write_change_file("comment", &[("core", "none")], "");

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn should_count_changes_from_the_last_release_when_it_came_after_the_base() {
    let fixture = create_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "// A comment.\n")
        .write_change_file("comment", &[("core", "none")], "")
        .commit();
    apply(&fixture.repository());
    fixture.commit();

    let report = Check::run(&fixture.repository(), Some("HEAD~2")).unwrap();

    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn should_accept_a_change_matching_skip() {
    let fixture = create_diamond();

    fixture.write_file("rs/core/tests/main.rs", "#[test]\nfn should_pass() {}\n");

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn should_report_a_shipped_package_without_a_project() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("rs")
        .write_crate("rs", "helpers", &[], None)
        .write_crate("rs", "app", &["helpers"], Some("app"))
        .write_release_record()
        .commit();

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert_eq!(
        report.errors,
        ["rs/app ships rs/helpers (its manifest), which has no [project]"]
    );
}

#[test]
fn should_report_released_apps_sharing_a_tag() {
    let fixture = create_diamond();

    fixture
        .write_file(
            "rs/left/reman.toml",
            "[project]\nkind = \"app\"\ntag = \"shared/v{version}\"\n",
        )
        .write_file(
            "rs/app/reman.toml",
            "[project]\nkind = \"app\"\ntag = \"shared/v{version}\"\n",
        )
        .commit();

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert_eq!(
        report.errors,
        ["released apps rs/app and rs/left share the tag shared/v{version}"]
    );
}

#[test]
fn should_accept_a_change_to_build_output() {
    let fixture = create_diamond();

    fixture.write_file("rs/core/target/debug/output", "built\n");

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert!(report.errors.is_empty(), "{:?}", report.errors);
}

#[test]
fn should_report_a_project_without_its_changelog() {
    let fixture = create_diamond();

    std::fs::remove_file(fixture.root().join("rs/left/CHANGELOG.md")).unwrap();

    let report = Check::run(&fixture.repository(), None).unwrap();

    assert_eq!(
        report.errors,
        ["rs/left has no changelog rs/left/CHANGELOG.md (`reman init` writes one)"]
    );
}

#[test]
fn should_count_a_directory_build_file_as_a_change_of_the_dotnet_projects_below_it() {
    let fixture = RepositoryFixture::new();
    let project = "<Project Sdk=\"Microsoft.NET.Sdk\" />\n";
    let props = "<Project><PropertyGroup><Version>0.1.0</Version></PropertyGroup></Project>\n";

    fixture
        .write_file("dotnet/reman.toml", "[workspace]\nlanguage = \"dotnet\"\n")
        .write_file("dotnet/Directory.Build.props", props)
        .write_file("dotnet/Directory.Build.targets", "<Project />\n")
        .write_file("dotnet/Directory.Packages.props", "<Project />\n")
        .write_file("dotnet/App/App.csproj", project)
        .write_file("dotnet/Lib/Lib.csproj", project)
        .write_file("dotnet/Lib/tests/Lib.Tests.csproj", project)
        .write_file("dotnet/Tool/Tool.csproj", project);

    for name in ["App", "Lib"] {
        fixture
            .write_file(
                &format!("dotnet/{name}/reman.toml"),
                "[project]\nkind = \"library\"\n",
            )
            .write_file(
                &format!("dotnet/{name}/CHANGELOG.md"),
                &format!("# {name}\n"),
            );
    }

    fixture.write_release_record().commit();

    let release = fixture.head();

    for (file, text) in [
        (
            "dotnet/Directory.Build.props",
            props.replace("<Version>", "<Nullable>enable</Nullable><Version>"),
        ),
        (
            "dotnet/Directory.Build.targets",
            "<Project><Target Name=\"Pack\" /></Project>\n".to_owned(),
        ),
        (
            "dotnet/Directory.Packages.props",
            "<Project><ItemGroup /></Project>\n".to_owned(),
        ),
    ] {
        let original = fixture.read_file(file);

        fixture.write_file(file, &text);

        let repository = fixture.repository();
        let report = Check::run(&repository, None).unwrap();
        let impact = Diff::from_revision(&repository, None)
            .unwrap()
            .impact(&repository)
            .into_iter()
            .map(|node| repository.nodes[node].id.clone())
            .collect::<Vec<_>>();

        assert_eq!(
            report.errors,
            ["App", "Lib"].map(|name| format!(
                "dotnet/{name} changed since {} ({file}) but no change file names it (`reman change dotnet/{name}:<level>`, `none` if it needs no release)",
                &release[..10]
            )),
            "{file}"
        );
        assert_eq!(
            impact,
            ["dotnet/App", "dotnet/Lib", "dotnet/Tool"],
            "{file}"
        );

        fixture.write_file(file, &original);
    }
}

#[test]
fn should_count_changes_from_each_project_s_release_past_an_unrelated_record_edit() {
    let fixture = create_diamond();
    let release = fixture.head();
    let record = fixture.read_file(".changes/release.toml");

    fixture
        .write_file(
            ".changes/release.toml",
            &format!("{record}\"rs/removed\" = \"0.1.0\"\n"),
        )
        .commit()
        .write_file("rs/core/src/lib.rs", "pub fn before_the_edit() {}\n")
        .commit()
        .write_file(
            ".changes/release.toml",
            &format!("# Edited by hand.\n{record}"),
        )
        .commit()
        .write_file("rs/app/src/lib.rs", "pub fn after_the_edit() {}\n")
        .commit();

    let repository = fixture.repository();
    let report = Check::run(&repository, None).unwrap();
    let impact = Diff::from_revision(&repository, None)
        .unwrap()
        .impact(&repository)
        .into_iter()
        .map(|node| repository.nodes[node].id.clone())
        .collect::<Vec<_>>();
    let mut errors = report.errors;

    errors.sort();

    assert_eq!(
        errors,
        [("app", "rs/app/src/lib.rs"), ("core", "rs/core/src/lib.rs")].map(|(name, file)| format!(
            "rs/{name} changed since {} ({file}) but no change file names it (`reman change rs/{name}:<level>`, `none` if it needs no release)",
            &release[..10]
        ))
    );
    assert_eq!(impact.len(), 4, "{impact:?}");
}

#[test]
fn should_count_changes_from_the_release_that_raised_a_project() {
    let fixture = create_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn released() {}\n")
        .write_change_file("core", &[("core", "patch")], "A function.")
        .commit();
    apply(&fixture.repository());
    fixture.commit();

    let release = fixture.head();

    assert_eq!(
        Check::run(&fixture.repository(), None).unwrap().errors,
        Vec::<String>::new()
    );

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn unreleased() {}\n")
        .commit();

    assert_eq!(
        Check::run(&fixture.repository(), None).unwrap().errors,
        [format!(
            "rs/core changed since {} (rs/core/src/lib.rs) but no change file names it (`reman change rs/core:<level>`, `none` if it needs no release)",
            &release[..10]
        )]
    );
}

#[test]
fn should_count_changes_from_the_release_that_named_a_project_none() {
    let fixture = create_diamond();

    fixture
        .write_file("rs/core/src/lib.rs", "// A comment.\n")
        .write_change_file("comment", &[("core", "none")], "")
        .commit();
    apply(&fixture.repository());
    fixture.commit();

    let release = fixture.head();

    assert_eq!(
        Check::run(&fixture.repository(), None).unwrap().errors,
        Vec::<String>::new()
    );

    fixture
        .write_file("rs/core/src/lib.rs", "pub fn unreleased() {}\n")
        .commit();

    assert_eq!(
        Check::run(&fixture.repository(), None).unwrap().errors,
        [format!(
            "rs/core changed since {} (rs/core/src/lib.rs) but no change file names it (`reman change rs/core:<level>`, `none` if it needs no release)",
            &release[..10]
        )]
    );
}
