use reman_es_core::Scope;

use crate::support::Fixture;

#[test]
fn should_link_a_dotnet_project_through_a_folder_property() {
    let fixture = Fixture::new();

    fixture
        .write_file(
            "dotnet/Directory.Build.props",
            "<Project><PropertyGroup><Libraries>$([System.IO.Path]::GetFullPath('$(MSBuildThisFileDirectory)'))</Libraries></PropertyGroup></Project>\n",
        )
        .write_file("dotnet/reman.toml", "[workspace]\nlanguage = \"dotnet\"\n")
        .write_file("dotnet/core/src/Core.csproj", "<Project><PropertyGroup><Version>1.0.0</Version></PropertyGroup></Project>\n")
        .write_file(
            "dotnet/plugin/src/Plugin.csproj",
            "<Project><ItemGroup><Compile Include=\"$(Libraries)core/src/**/*.cs\" /></ItemGroup></Project>\n",
        );

    let repository = fixture.repository();

    assert_eq!(
        Fixture::format_edges(&repository, Scope::Normal),
        ["dotnet/Plugin -> dotnet/Core"]
    );
}
