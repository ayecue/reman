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
