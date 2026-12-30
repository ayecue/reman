use std::path::{Path, PathBuf};

use reman_vcs_core::FileSpan;

use crate::support::create_histories;

#[test]
fn should_list_a_file_changed_in_a_commit_since_the_base() {
    for (fixture, base) in create_histories() {
        let files = fixture.open(fixture.root()).diff_paths(&base).unwrap();

        assert_eq!(files, [PathBuf::from("changed.txt")], "{}", fixture.name());
    }
}

#[test]
fn should_list_each_untracked_file_of_a_new_folder() {
    for (fixture, _) in create_histories() {
        fixture
            .write_file("new/a.txt", "a\n")
            .write_file("new/inner/b.txt", "b\n");

        let checkout = fixture.open(fixture.root());

        let files = checkout
            .diff_paths(&checkout.head().unwrap().unwrap())
            .unwrap();

        assert_eq!(
            files,
            [PathBuf::from("new/a.txt"), PathBuf::from("new/inner/b.txt")],
            "{}",
            fixture.name()
        );
    }
}

#[test]
fn should_return_nested_paths_with_native_separators() {
    for (fixture, base) in create_histories() {
        fixture.write_file("committed/inner/a.txt", "a\n").commit();
        fixture.write_file("untracked/inner/b.txt", "b\n");

        let checkout = fixture.open(fixture.root());
        let diff_path = Path::new("committed").join("inner").join("a.txt");
        let status_path = Path::new("untracked").join("inner").join("b.txt");

        // `PathBuf` equality compares components, so on Windows `a/b` equals `a\b`; the `Debug` form tells them apart.
        assert_eq!(
            format!("{:?}", checkout.diff_paths(&base).unwrap()),
            format!(
                "{:?}",
                [PathBuf::from("changed.txt"), diff_path, status_path.clone()]
            ),
            "{}",
            fixture.name()
        );
        assert_eq!(
            format!("{:?}", checkout.status().unwrap()),
            format!("{:?}", [status_path]),
            "{}",
            fixture.name()
        );
    }
}

#[test]
fn should_not_list_a_file_changed_back_to_its_content_at_the_base() {
    for (fixture, base) in create_histories() {
        fixture.write_file("changed.txt", "first\n");

        let files = fixture.open(fixture.root()).diff_paths(&base).unwrap();

        assert!(files.is_empty(), "{}: {files:?}", fixture.name());
    }
}

#[test]
fn should_find_the_last_commit_changing_a_file() {
    for (fixture, base) in create_histories() {
        fixture.write_file("other.txt", "other\n").commit();

        let commit = fixture
            .open(fixture.root())
            .last_commit_of(Path::new("stable.txt"))
            .unwrap();

        assert_eq!(commit, Some(base), "{}", fixture.name());
    }
}

#[test]
fn should_read_a_file_at_a_commit() {
    for (fixture, base) in create_histories() {
        let text = fixture
            .open(fixture.root())
            .show(&base, Path::new("changed.txt"))
            .unwrap();

        assert_eq!(text.as_deref(), Some("first\n"), "{}", fixture.name());
    }
}

#[test]
fn should_read_the_bytes_of_a_binary_file_at_a_commit() {
    let contents = [0x54, 0x00, 0xdb, 0xff];

    for (fixture, _) in create_histories() {
        std::fs::write(fixture.root().join("data.bin"), contents).unwrap();
        fixture.commit();

        let bytes = fixture
            .open(fixture.root())
            .read("HEAD", Path::new("data.bin"))
            .unwrap();

        assert_eq!(bytes.as_deref(), Some(&contents[..]), "{}", fixture.name());
    }
}

#[test]
fn should_read_paths_relative_to_a_folder_inside_the_working_tree() {
    for (fixture, base) in create_histories() {
        fixture
            .write_file("sub/inner.txt", "inner\n")
            .commit()
            .write_file("outside.txt", "outside\n");

        let files = fixture
            .open(&fixture.root().join("sub"))
            .diff_paths(&base)
            .unwrap();

        assert_eq!(files, [PathBuf::from("inner.txt")], "{}", fixture.name());
    }
}

#[test]
fn should_resolve_a_revision_counted_back_from_head() {
    for (fixture, base) in create_histories() {
        let checkout = fixture.open(fixture.root());

        let revision = checkout.resolve("HEAD~1").unwrap();

        assert_eq!(revision, Some(base.clone()), "{}", fixture.name());
        assert!(
            checkout.is_ancestor(&base, "HEAD").unwrap(),
            "{}",
            fixture.name()
        );
    }
}

#[test]
fn should_list_the_uncommitted_files() {
    for (fixture, _) in create_histories() {
        fixture
            .write_file("changed.txt", "third\n")
            .write_file("added.txt", "added\n");

        let files = fixture.open(fixture.root()).status().unwrap();

        assert_eq!(
            files,
            [PathBuf::from("added.txt"), PathBuf::from("changed.txt")],
            "{}",
            fixture.name()
        );
    }
}

#[test]
fn should_name_no_commit_for_an_unknown_revision() {
    for (fixture, _) in create_histories() {
        let checkout = fixture.open(fixture.root());

        assert_eq!(
            checkout.resolve("no-such-branch").unwrap(),
            None,
            "{}",
            fixture.name()
        );
        assert_eq!(
            checkout.tag_commit("v9").unwrap(),
            None,
            "{}",
            fixture.name()
        );
    }
}

#[test]
fn should_read_a_file_history_in_spans_of_one_text() {
    for (fixture, base) in create_histories() {
        let first = fixture.open(fixture.root()).head().unwrap().unwrap();

        fixture.write_file("other.txt", "other\n").commit();

        let checkout = fixture.open(fixture.root());
        let head = checkout.head().unwrap().unwrap();
        let spans = checkout
            .file_history("HEAD", Path::new("changed.txt"))
            .unwrap();

        assert_eq!(
            spans,
            [
                FileSpan {
                    newest: head,
                    oldest: first,
                    text: Some("second\n".to_owned()),
                },
                FileSpan {
                    newest: base.clone(),
                    oldest: base,
                    text: Some("first\n".to_owned()),
                },
            ],
            "{}",
            fixture.name()
        );
    }
}

#[test]
fn should_read_the_commit_a_tag_names() {
    for (fixture, base) in create_histories() {
        fixture.tag("v1");

        assert_eq!(
            fixture.open(fixture.root()).tag_commit("v1").unwrap(),
            fixture.open(fixture.root()).head().unwrap(),
            "{}",
            fixture.name()
        );
        assert_ne!(
            Some(base),
            fixture.open(fixture.root()).tag_commit("v1").unwrap()
        );
    }
}
