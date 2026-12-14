use std::path::Path;

use indexmap::IndexMap;
use reman_core::changes::{ChangeFile, Level};

use crate::support::RepositoryFixture;

#[test]
fn should_measure_a_minor_move_between_two_part_versions() {
    let level = Level::compare_versions("1.0", "1.1");

    assert_eq!(level, Some(Level::Minor));
}

#[test]
fn should_measure_a_major_move_between_three_part_versions() {
    let level = Level::compare_versions("1.4.2", "2.0.0");

    assert_eq!(level, Some(Level::Major));
}

#[test]
fn should_measure_no_major_or_minor_move_as_a_patch() {
    let level = Level::compare_versions("1.4.2", "1.4.3");

    assert_eq!(level, Some(Level::Patch));
}

#[test]
fn should_read_the_projects_and_note_of_a_change_file() {
    let text = "---\nrs/core: minor\n\"web-app\": patch\n---\n\nA note.\n";

    let file = ChangeFile::parse(Path::new(".changes/a.md"), text).unwrap();

    assert_eq!(
        (file.levels.into_iter().collect::<Vec<_>>(), file.note),
        (
            vec![
                ("rs/core".to_owned(), Level::Minor),
                ("web-app".to_owned(), Level::Patch)
            ],
            "A note.".to_owned()
        )
    );
}

#[test]
fn should_reject_a_change_file_naming_a_project_twice() {
    let text = "---\ncore: minor\ncore: patch\n---\n\nA note.\n";

    let result = ChangeFile::parse(Path::new(".changes/a.md"), text);

    assert!(result.is_err());
}

#[test]
fn should_reject_an_unknown_level() {
    let text = "---\ncore: huge\n---\n\nA note.\n";

    let result = ChangeFile::parse(Path::new(".changes/a.md"), text);

    assert!(result.is_err());
}

#[test]
fn should_read_back_a_rendered_change_file() {
    let levels = IndexMap::from([("rs/core".to_owned(), Level::Major)]);
    let text = ChangeFile::render(&levels, "Breaks `x`.").unwrap();

    let file = ChangeFile::parse(Path::new(".changes/a.md"), &text).unwrap();

    assert_eq!((file.levels, file.note), (levels, "Breaks `x`.".to_owned()));
}

#[test]
fn should_name_a_change_file_after_the_first_words_of_its_note() {
    let fixture = RepositoryFixture::new();

    fixture.commit();

    let repository = fixture.repository();

    let name = repository
        .changes()
        .file_name("`Clock::sleep_until` waits for the world clock, not the wall clock.");

    assert_eq!(name, "clock-sleep-until-waits-for-the-world-clock.md");
}

#[test]
fn should_reject_a_change_file_outside_the_pending_folder() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(".changes/loose.md", "---\n---\n\nLoose.\n")
        .commit();

    let repository = fixture.repository();

    let result = repository.changes().files();

    assert!(
        result.is_err_and(|error| error.to_string().contains(".changes/pending")),
        "a loose change file is accepted"
    );
}

#[test]
fn should_ignore_the_change_files_of_released_folders() {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            ".changes/2026-01-01/old.md",
            "---\nmissing: patch\n---\n\nOld.\n",
        )
        .commit();

    let repository = fixture.repository();

    let files = repository.changes().files().unwrap();

    assert!(files.is_empty());
}
