use reman_core::release::changelog::Changelog;
use reman_core::release::{PublishOptions, Publisher};

use crate::support::Fixture;
use crate::support::release::{apply, create_diamond, create_plan, format_versions};

#[test]
fn should_bump_a_dependent_once_for_two_changed_dependencies() {
    let fixture = create_diamond();

    fixture
        .write_change_file("left", &[("left", "minor")], "Left.")
        .write_change_file("right", &[("right", "patch")], "Right.");

    let repository = fixture.repository();
    let plan = create_plan(&repository);

    assert_eq!(
        format_versions(&repository, &plan),
        [
            "rs/left 0.1.0 -> 0.2.0",
            "rs/right 0.1.0 -> 0.1.1",
            "rs/app 0.1.0 -> 0.1.1"
        ]
    );
}

#[test]
fn should_bump_by_the_furthest_level_of_its_change_files() {
    let fixture = create_diamond();

    fixture
        .write_change_file("one", &[("app", "patch")], "One.")
        .write_change_file("two", &[("app", "major")], "Two.");

    let repository = fixture.repository();
    let plan = create_plan(&repository);

    assert_eq!(
        format_versions(&repository, &plan),
        ["rs/app 0.1.0 -> 1.0.0"]
    );
}

#[test]
fn should_bump_a_project_named_twice_in_one_change_file_by_its_furthest_level() {
    let fixture = create_diamond();

    fixture.write_change_file("twice", &[("rs/app", "major"), ("app", "patch")], "Twice.");

    let repository = fixture.repository();
    let plan = create_plan(&repository);

    assert_eq!(
        format_versions(&repository, &plan),
        ["rs/app 0.1.0 -> 1.0.0"]
    );
    apply(&repository);
    assert_eq!(
        fixture.read("rs/app/CHANGELOG.md"),
        "# app\n\n## 1.0.0 · 2026-02-02\n\n### Major changes\n\n- Twice.\n"
    );
}

#[test]
fn should_not_release_a_project_named_none() {
    let fixture = create_diamond();

    fixture.write_change_file("comments", &[("core", "none")], "");

    let repository = fixture.repository();
    let plan = create_plan(&repository);

    assert!(plan.releases.is_empty());
}

#[test]
fn should_prefix_a_dependency_note_with_the_project_it_was_made_in() {
    let fixture = create_diamond();

    fixture.write_change_file("core", &[("core", "minor")], "Faster lookups.");
    apply(&fixture.repository());

    let changelog = fixture.read("rs/app/CHANGELOG.md");

    assert_eq!(
        changelog,
        "# app\n\n## 0.1.1 · 2026-02-02\n\n### Patch changes\n\n- core: Faster lookups.\n"
    );
}

#[test]
fn should_write_a_change_reaching_a_project_twice_once() {
    let fixture = create_diamond();

    fixture.write_change_file(
        "both",
        &[("left", "patch"), ("right", "patch")],
        "Both sides.",
    );
    apply(&fixture.repository());

    let changelog = fixture.read("rs/app/CHANGELOG.md");

    assert_eq!(
        changelog,
        "# app\n\n## 0.1.1 · 2026-02-02\n\n### Patch changes\n\n- left, right: Both sides.\n"
    );
}

#[test]
fn should_move_the_change_files_into_the_folder_of_the_release() {
    let fixture = create_diamond();

    fixture.write_change_file("core", &[("core", "patch")], "Core.");
    apply(&fixture.repository());

    let change_file_state = (
        fixture.exists(".changes/pending/core.md"),
        fixture.read(".changes/2026-02-02/core.md"),
    );

    assert_eq!(
        change_file_state,
        (false, "---\ncore: patch\n---\n\nCore.\n".to_owned())
    );
}

#[test]
fn should_number_the_folder_of_a_second_release_on_one_day() {
    let fixture = create_diamond();

    fixture.write_change_file("core", &[("core", "patch")], "Core.");
    apply(&fixture.repository());
    fixture.write_change_file("left", &[("left", "patch")], "Left.");
    apply(&fixture.repository());

    let exists = fixture.exists(".changes/2026-02-02-2/left.md");

    assert!(exists);
}

#[test]
fn should_record_the_released_versions() {
    let fixture = create_diamond();

    fixture.write_change_file("core", &[("core", "patch")], "Core.");
    apply(&fixture.repository());

    let record = fixture.read(".changes/release.toml");

    assert!(
        record.contains("\"rs/core\" = \"0.1.1\"") && record.contains("\"rs/left\" = \"0.1.1\""),
        "{record}"
    );
}

#[test]
fn should_insert_a_section_above_the_newest_release() {
    let initial_changelog = "# app\n\nIntro.\n\n## 0.1.0 · 2026-01-01\n\n- First.\n";

    let changelog =
        Changelog::new(initial_changelog).insert_section("## 0.2.0 · 2026-02-02\n\n- Second.\n");

    assert_eq!(
        changelog,
        "# app\n\nIntro.\n\n## 0.2.0 · 2026-02-02\n\n- Second.\n\n## 0.1.0 · 2026-01-01\n\n- First.\n"
    );
}

#[test]
fn should_publish_an_app_without_a_tag() {
    let fixture = create_diamond();
    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: true,
        draft: true,
        offline: true,
        ..PublishOptions::default()
    };

    let publications = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut Vec::new())
        .unwrap();

    assert_eq!(
        publications
            .iter()
            .map(|app| app.tag.as_str())
            .collect::<Vec<_>>(),
        ["app/v0.1.0"]
    );
}

#[test]
fn should_list_an_app_tagged_at_head_without_creating_its_release() {
    let fixture = create_diamond();

    fixture.tag("app/v0.1.0");

    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: true,
        draft: true,
        offline: true,
        ..PublishOptions::default()
    };

    let publications = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut Vec::new())
        .unwrap();

    assert_eq!(
        publications
            .iter()
            .map(|app| (app.tag.as_str(), app.is_new))
            .collect::<Vec<_>>(),
        [("app/v0.1.0", false)]
    );
}

#[test]
fn should_not_publish_an_app_whose_tag_names_an_earlier_commit() {
    let fixture = create_diamond();

    fixture.tag("app/v0.1.0");
    fixture.write_file("notes.txt", "later\n").commit();

    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: true,
        draft: true,
        offline: true,
        ..PublishOptions::default()
    };
    let mut log = Vec::new();

    let publications = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut log)
        .unwrap();

    let log = String::from_utf8(log).unwrap();

    assert!(publications.is_empty());
    assert!(
        log.contains("released before: app/v0.1.0 names the earlier commit "),
        "{log}"
    );
}

#[test]
fn should_mark_the_latest_app_in_the_publications() {
    let fixture = create_diamond();

    fixture
        .write_file(
            "rs/app/reman.toml",
            "[project]\nkind = \"app\"\nlatest = true\n",
        )
        .commit();

    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: true,
        draft: true,
        offline: true,
        ..PublishOptions::default()
    };

    let publications = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut Vec::new())
        .unwrap();

    assert_eq!(
        publications
            .iter()
            .map(|app| (app.tag.as_str(), app.latest, app.is_new))
            .collect::<Vec<_>>(),
        [("app/v0.1.0", true, true)]
    );
}

#[test]
fn should_publish_an_app_under_its_own_tag() {
    let fixture = create_diamond();

    fixture
        .write_file(
            "rs/app/reman.toml",
            "[project]\nkind = \"app\"\ntag = \"tool/v{version}\"\n",
        )
        .commit();

    let repository = fixture.repository();
    let options = PublishOptions {
        dry_run: true,
        draft: true,
        offline: true,
        ..PublishOptions::default()
    };

    let publications = Publisher::new(&repository, &options)
        .unwrap()
        .publish(&mut Vec::new())
        .unwrap();

    assert_eq!(
        publications
            .iter()
            .map(|app| app.tag.as_str())
            .collect::<Vec<_>>(),
        ["tool/v0.1.0"]
    );
}

#[test]
fn should_read_the_notes_of_a_release_up_to_the_next() {
    let text = "# app\n\n## 0.2.0 · 2026-02-02\n\n- Second.\n\n```text\n## 9.9.9 is not a heading\n```\n\n## 0.1.0 · 2026-01-01\n\n- First.\n";

    let notes = Changelog::new(text).notes_of("0.2.0");

    assert_eq!(
        notes.as_deref(),
        Some("- Second.\n\n```text\n## 9.9.9 is not a heading\n```")
    );
}

#[test]
fn should_refuse_a_lock_command_of_a_language_without_one() {
    let fixture = Fixture::new();

    fixture.write_file(
        "reman.toml",
        &format!(
            "{}[languages.rust]\nlock = \"true {{folders}}\"\n",
            crate::support::ROOT_FILE
        ),
    );

    let error = fixture
        .reman()
        .load(fixture.root())
        .err()
        .unwrap()
        .to_string();

    assert_eq!(error, "[languages.rust]: unknown key `lock`");
}
