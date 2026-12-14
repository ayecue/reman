use crate::support::RepositoryFixture;

#[test]
fn should_replace_every_version_element_of_a_dotnet_package_keeping_its_layout() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("dotnet/Directory.Build.props", "<Project />\n")
        .write_file("dotnet/reman.toml", "[workspace]\nlanguage = \"dotnet\"\n")
        .write_file(
            "dotnet/hook/src/Hook.csproj",
            "<Project>\n  <PropertyGroup>\n    <Version>1.2.6</Version>\n    <AssemblyVersion> 1.2.6 </AssemblyVersion>\n    <Description>1.2.6</Description>\n  </PropertyGroup>\n</Project>\n",
        )
        .write_file("dotnet/hook/reman.toml", "[project]\nkind = \"library\"\n")
        .write_release_record()
        .commit()
        .write_change_file("hook", &[("Hook", "patch")], "Hook.");
    RepositoryFixture::apply(&fixture.repository());

    let project = fixture.read_file("dotnet/hook/src/Hook.csproj");

    assert_eq!(
        project,
        "<Project>\n  <PropertyGroup>\n    <Version>1.2.7</Version>\n    <AssemblyVersion> 1.2.7 </AssemblyVersion>\n    <Description>1.2.6</Description>\n  </PropertyGroup>\n</Project>\n"
    );
}
