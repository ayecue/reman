use std::process::Command;

use reman_protocol_client::vcs_client::{self, ReadCheckout, ReadFileContents, ReadFiles};
use reman_worker_manager::WorkerKind;
use reman_worker_test_support::TestWorker;

#[test]
fn should_serve_git() {
    let worker = TestWorker::start("reman-git", env!("CARGO_BIN_EXE_reman-git")).unwrap();

    assert_eq!(worker.list_protocols(), ["reman-vcs 2.1"]);

    assert_eq!(
        worker.list_names(),
        [(WorkerKind::VersionControl, vec!["git".to_owned()])]
    );
}

#[test]
fn should_read_a_checkout_and_a_file_at_head() {
    let dir = tempfile::tempdir().unwrap();
    let git = |arguments: &[&str]| {
        let mut command = Command::new("git");

        // `git rebase --exec` sets `GIT_DIR` and other variables that redirect nested Git commands to another repository.
        for (variable, _) in std::env::vars_os() {
            if variable.to_string_lossy().starts_with("GIT_") {
                command.env_remove(variable);
            }
        }

        let status = command
            .args(arguments)
            .current_dir(dir.path())
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .status()
            .unwrap();

        assert!(status.success(), "git {arguments:?}");
    };

    git(&["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(dir.path().join("notes.txt"), "First.\n").unwrap();
    std::fs::write(dir.path().join("data.bin"), [0x00, 0xff]).unwrap();
    git(&["add", "notes.txt", "data.bin"]);
    git(&["commit", "--quiet", "-m", "First"]);
    std::fs::write(dir.path().join("notes.txt"), "Second.\n").unwrap();

    let worker = TestWorker::start_in("reman-git", env!("CARGO_BIN_EXE_reman-git"), dir).unwrap();
    let checkout = worker
        .call::<vcs_client::Reman, _, _>(ReadCheckout {
            version_control: "git".into(),
        })
        .unwrap()
        .checkout;
    let files = worker
        .collect::<vcs_client::Reman, _, _>(ReadFiles {
            version_control: "git".into(),
            revision: "HEAD".into(),
            paths: vec!["notes.txt".to_owned(), "absent.txt".to_owned()].into(),
        })
        .unwrap();

    let contents = worker
        .collect::<vcs_client::Reman, _, _>(ReadFileContents {
            version_control: "git".into(),
            revision: "HEAD".into(),
            paths: vec!["data.bin".to_owned(), "absent.bin".to_owned()].into(),
        })
        .unwrap();

    assert_eq!(checkout.status, ["notes.txt"]);
    assert!(checkout.head.is_some());
    assert_eq!(
        files.into_iter().map(|file| file.text).collect::<Vec<_>>(),
        [Some("First.\n".to_owned()), None]
    );
    assert_eq!(
        contents
            .iter()
            .map(|file| file.contents.as_deref())
            .collect::<Vec<_>>(),
        [Some(&[0x00, 0xff][..]), None]
    );
}
