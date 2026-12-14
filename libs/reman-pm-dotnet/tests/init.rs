use std::path::Path;

use reman_core::init::Initializer;

use crate::support::RepositoryFixture;

#[test]
fn should_leave_out_a_dotnet_package_whose_projects_are_not_packable() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "dotnet/tool/src/Tool.csproj",
            "<Project><PropertyGroup><IsPackable>false</IsPackable></PropertyGroup></Project>\n",
        )
        .write_file(
            "dotnet/tool/tests/Tool.Tests.csproj",
            "<Project><PropertyGroup><IsTestProject>true</IsTestProject></PropertyGroup></Project>\n",
        )
        .write_file("dotnet/tool/Tool.slnx", "<Solution />\n")
        .write_file("dotnet/reman.toml", "[workspace]\nlanguage = \"dotnet\"\n")
        .commit();

    let outcome = Initializer::run(
        &fixture.reman(),
        &RepositoryFixture::create_init_options(&[], &[]),
    )
    .unwrap();

    assert!(outcome.report.contains("dotnet/Tool"), "{}", outcome.report);
}

#[test]
fn should_propose_a_lone_project_at_the_root_as_its_own_workspace() {
    let fixture = RepositoryFixture::new();

    std::fs::remove_file(fixture.root().join("reman.toml")).unwrap();
    fixture
        .write_file(
            "Tool.csproj",
            "<Project><PropertyGroup><Version>0.4.0</Version></PropertyGroup></Project>\n",
        )
        .write_file(
            "tests/Tool.Tests/Tool.Tests.csproj",
            "<Project><PropertyGroup><IsTestProject>true</IsTestProject><Version>9.9.9</Version></PropertyGroup></Project>\n",
        );

    let outcome = Initializer::run(
        &fixture.reman(),
        &RepositoryFixture::create_init_options(&[], &[]),
    )
    .unwrap();
    let root_file = outcome
        .edits
        .read(Path::new("reman.toml"))
        .unwrap()
        .unwrap();

    assert!(
        root_file.contains("\n[project]\nkind = \"library\"\n")
            && root_file.contains("\n[workspace]\nlanguage = \"dotnet\"\n"),
        "{root_file}"
    );
    assert!(
        outcome
            .edits
            .read(Path::new(".changes/release.toml"))
            .unwrap()
            .unwrap()
            .contains("\"dotnet/Tool\" = \"0.4.0\""),
    );
}
