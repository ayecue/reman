use reman_test_support::Fixture;
use reman_worker_test::HistoryFake;

#[test]
fn should_refuse_a_group_whose_history_gives_its_projects_different_versions() {
    let fixture = Fixture::with_ecosystems(|builder| builder.ecosystem(HistoryFake));

    fixture
        .write_file("hi/history-workspace", "")
        .write_file("hi/reman.toml", "[workspace]\nlanguage = \"history\"\n");

    for name in ["base", "tool"] {
        fixture
            .write_file(
                &format!("hi/{name}/history.toml"),
                "version = \"1.0\"\ngroup = \"hi/VERSION\"\n",
            )
            .write_file(
                &format!("hi/{name}/reman.toml"),
                "[project]\nkind = \"library\"\n",
            )
            .write_file(&format!("hi/{name}/CHANGELOG.md"), &format!("# {name}\n"));
    }

    fixture
        .write_release_record()
        .commit()
        .write_file(
            "hi/base/history.toml",
            "version = \"1.1\"\ngroup = \"hi/VERSION\"\n",
        )
        .write_change_file("base", &[("hi/base", "minor")], "Base.");

    let error = Fixture::prepare(&fixture.repository())
        .err()
        .unwrap()
        .to_string();

    assert_eq!(
        error,
        "hi/base, hi/tool share hi/VERSION, which releases them at one version, but the plan gives them different \
         versions: hi/base 1.1, hi/tool 1.0 (unchanged)"
    );
}
