use reman_core::tasks::Mode;

use crate::support::RepositoryFixture;

#[test]
fn should_run_a_repository_task_of_an_ecosystem_only_with_its_workspace() {
    let without = RepositoryFixture::create_diamond();
    let with = RepositoryFixture::create_diamond();

    with.write_file("dotnet/Directory.Build.props", "<Project />\n")
        .write_file("dotnet/reman.toml", "[workspace]\nlanguage = \"dotnet\"\n")
        .write_file(
            "dotnet/hook/src/Hook.csproj",
            "<Project><PropertyGroup><Version>1.0.0</Version></PropertyGroup></Project>\n",
        );

    let commands = [without, with].map(|fixture| {
        RepositoryFixture::select_commands(
            &fixture.repository(),
            Mode::Run,
            &["install", "lint"],
            None,
        )
        .into_iter()
        .filter(|command| command.contains("dotnet"))
        .collect::<Vec<_>>()
    });

    assert_eq!(
        commands,
        [
            vec![],
            vec![
                ": dotnet csharpier check .".to_owned(),
                ": dotnet tool restore".to_owned()
            ]
        ]
    );
}
