use reman_es_core::{PathExt, Scope};

use crate::support::RepositoryFixture;

#[test]
fn should_link_a_dotnet_project_through_a_folder_property() {
    let fixture = RepositoryFixture::new();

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
        RepositoryFixture::format_edges(&repository, Scope::Normal),
        ["dotnet/Plugin -> dotnet/Core"]
    );
}

#[test]
fn should_depend_on_a_project_a_folder_property_references() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "Directory.Build.props",
            "<Project><PropertyGroup><Repository>$([System.IO.Path]::GetFullPath('$(MSBuildThisFileDirectory)'))</Repository></PropertyGroup></Project>\n",
        )
        .write_file("dotnet/reman.toml", "[workspace]\nlanguage = \"dotnet\"\n")
        .write_file(
            "dotnet/core/Core.csproj",
            "<Project><PropertyGroup><Version>1.0.0</Version></PropertyGroup></Project>\n",
        )
        .write_file(
            "dotnet/app/App.csproj",
            "<Project><PropertyGroup><Version>1.0.0</Version></PropertyGroup><ItemGroup><ProjectReference Include=\"$(Repository)dotnet/core/Core.csproj\" /></ItemGroup></Project>\n",
        );

    let repository = fixture.repository();

    assert_eq!(
        RepositoryFixture::format_edges(&repository, Scope::Normal),
        ["dotnet/App -> dotnet/Core"]
    );
}

#[test]
fn should_release_the_packages_of_a_shared_props_version_together_and_write_it_once() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "dotnet/lib/reman.toml",
            "[workspace]\nlanguage = \"dotnet\"\n",
        )
        .write_file(
            "dotnet/lib/Directory.Build.props",
            "<Project><PropertyGroup><Version>0.1.0</Version></PropertyGroup></Project>\n",
        )
        .write_file("dotnet/lib/src/Lib.csproj", "<Project></Project>\n")
        .write_file(
            "dotnet/lib/src/reman.toml",
            "[project]\nkind = \"library\"\n",
        )
        .write_file("dotnet/lib/src/CHANGELOG.md", "# Lib\n")
        .write_file(
            "dotnet/lib/sources/Lib.Sources.csproj",
            "<Project></Project>\n",
        )
        .write_file(
            "dotnet/lib/sources/reman.toml",
            "[project]\nkind = \"library\"\n",
        )
        .write_file("dotnet/lib/sources/CHANGELOG.md", "# Lib.Sources\n")
        .write_release_record()
        .commit()
        .write_change_file("lib", &[("dotnet/Lib", "minor")], "Lib.");

    let repository = fixture.repository();
    let plan = RepositoryFixture::create_plan(&repository);

    assert_eq!(
        RepositoryFixture::format_versions(&repository, &plan),
        [
            "dotnet/Lib.Sources 0.1.0 -> 0.2.0",
            "dotnet/Lib 0.1.0 -> 0.2.0"
        ]
    );

    RepositoryFixture::apply(&repository);

    assert_eq!(
        fixture.read_file("dotnet/lib/Directory.Build.props"),
        "<Project><PropertyGroup><Version>0.2.0</Version></PropertyGroup></Project>\n"
    );
}

#[test]
fn should_read_the_projects_of_a_solution_as_packages() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!("{}\n[workspace]\nlanguage = \"dotnet\"\n", RepositoryFixture::ROOT_FILE),
        )
        .write_file(
            "Directory.Build.props",
            "<Project><PropertyGroup><Version>0.1.0</Version></PropertyGroup></Project>\n",
        )
        .write_file(
            "Libraries.slnx",
            "<Solution>\n  <Folder Name=\"/core/\">\n    <Project Path=\"core/src/Core.csproj\" />\n    <Project Path=\"core\\tests\\Core.Tests.csproj\" />\n  </Folder>\n  <Project Path=\"tools/Tools.csproj\" />\n</Solution>\n",
        )
        .write_file("core/src/Core.csproj", "<Project></Project>\n")
        .write_file(
            "core/tests/Core.Tests.csproj",
            "<Project><ItemGroup><ProjectReference Include=\"../src/Core.csproj\" /></ItemGroup></Project>\n",
        )
        .write_file(
            "tools/Tools.csproj",
            "<Project><ItemGroup><ProjectReference Include=\"../core/src/Core.csproj\" /></ItemGroup></Project>\n",
        )
        .write_file("unlisted/Unlisted.csproj", "<Project></Project>\n");

    let repository = fixture.repository();

    assert_eq!(
        repository
            .nodes
            .iter()
            .map(|node| format!(
                "{} {} {} {}",
                node.id,
                node.path().to_slash(),
                node.package.version.as_deref().unwrap_or("-"),
                node.package.is_private
            ))
            .collect::<Vec<_>>(),
        [
            "dotnet/Core core/src 0.1.0 false",
            "dotnet/Core.Tests core/tests 0.1.0 true",
            "dotnet/Tools tools 0.1.0 false",
        ]
    );
    assert_eq!(
        RepositoryFixture::format_edges(&repository, Scope::Normal),
        ["dotnet/Tools -> dotnet/Core"]
    );
}

#[test]
fn should_read_the_projects_of_an_sln_solution() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("dotnet/reman.toml", "[workspace]\nlanguage = \"dotnet\"\n")
        .write_file(
            "dotnet/All.sln",
            "Microsoft Visual Studio Solution File, Format Version 12.00\nProject(\"{FAE04EC0-301F-11D3-BF4B-00C04F79EFBC}\") = \"Core\", \"core\\Core.csproj\", \"{11111111-1111-1111-1111-111111111111}\"\nEndProject\nProject(\"{2150E333-8FDC-42A3-9474-1A3956D46DE8}\") = \"Docs\", \"Docs\", \"{22222222-2222-2222-2222-222222222222}\"\nEndProject\n",
        )
        .write_file(
            "dotnet/core/Core.csproj",
            "<Project><PropertyGroup><Version>1.0.0</Version></PropertyGroup></Project>\n",
        );

    assert_eq!(
        fixture
            .repository()
            .nodes
            .iter()
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>(),
        ["dotnet/Core"]
    );
}
