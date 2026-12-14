use std::time::{Duration, Instant};

use reman_protocol_client::ecosystem_client;
use reman_schema::reman::Options;
use reman_test_worker::HistoryFake;

use crate::support::WorkerFixture;
use crate::support::slow::{SlowFake, SlowWorker, StallFake};

/// Each workspace exceeds the ping timeout, and all workspaces exceed the no-progress timeout.
/// Handler threads let the channel thread respond to pings; each stream item resets the no-progress timeout.
#[test]
fn should_stream_a_long_call_while_health_checks_run() {
    let worker = SlowWorker::start();
    let start = Instant::now();
    let mut workspaces = Vec::new();

    worker
        .connection
        .call_stream::<ecosystem_client::Reman, _, _>(
            ecosystem_client::ReadPackages {
                ecosystem: SlowFake::NAME.into(),
                build_folders: Vec::new().into(),
                workspaces: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()].into(),
            },
            &mut |packages: ecosystem_client::WorkspacePackages| {
                workspaces.push(packages.workspace.path);
            },
        )
        .unwrap()
        .ok()
        .unwrap();

    assert_eq!(workspaces, ["a", "b", "c"]);
    assert!(start.elapsed() >= SlowFake::PAUSE * 3);
}

/// The control case: a handler on the channel thread prevents ping responses.
#[test]
fn should_close_the_connection_when_the_worker_responds_to_no_ping() {
    let connection = StallFake::start();
    let start = Instant::now();
    let error = connection
        .call::<ecosystem_client::Reman, _, _>(ecosystem_client::CheckOptions {
            ecosystem: "stall".into(),
            options: Options {
                text: String::new(),
            },
        })
        .err()
        .unwrap();

    assert_eq!(
        format!("{error:#}"),
        "the worker stall (in this process) gave no response to CheckOptions: it stopped responding to health \
         checks"
    );
    assert!(start.elapsed() < SlowFake::PAUSE);
}

#[test]
fn should_stop_a_worker_whose_call_hangs() {
    let worker = SlowWorker::start();
    let start = Instant::now();
    let error = worker
        .connection
        .call::<ecosystem_client::Reman, _, _>(ecosystem_client::CheckOptions {
            ecosystem: SlowFake::NAME.into(),
            options: Options {
                text: "hang = true\n".to_owned(),
            },
        })
        .err()
        .unwrap();

    assert_eq!(
        format!("{error:#}"),
        "the worker slow (in this process) gave no response to CheckOptions within 30 s; reman stopped it"
    );
    assert!(start.elapsed() < Duration::from_secs(40));
    assert!(
        worker
            .connection
            .call::<ecosystem_client::Reman, _, _>(ecosystem_client::CheckOptions {
                ecosystem: SlowFake::NAME.into(),
                options: Options {
                    text: String::new(),
                },
            })
            .is_err()
    );
}

#[test]
fn should_name_the_worker_that_stops_during_a_stream() {
    let fixture = WorkerFixture::new();
    let lock = fixture.update();

    fixture.install(&lock);
    std::fs::create_dir_all(fixture.root().join("first")).unwrap();
    std::fs::create_dir_all(fixture.root().join("crash")).unwrap();

    let manager = fixture.open(&lock, &[]);
    let signal = fixture.root().join("crash").join(HistoryFake::CRASH_SIGNAL);
    let mut workspaces = Vec::new();
    let error = manager
        .call_stream::<ecosystem_client::Reman, _, _>(
            0,
            ecosystem_client::ReadPackages {
                ecosystem: "history".into(),
                build_folders: Vec::new().into(),
                workspaces: vec!["first".to_owned(), "crash".to_owned()].into(),
            },
            // Signal only after reman receives the first workspace.
            &mut |packages: ecosystem_client::WorkspacePackages| {
                workspaces.push(packages.workspace.path);
                std::fs::write(&signal, "").unwrap();
            },
        )
        .unwrap_err();
    let message = format!("{error:#}");

    assert_eq!(workspaces, ["first"]);
    assert!(
        message.starts_with("the worker reman-test-worker (")
            && message.contains("stopped during ReadPackages: exit code 101")
            && message.contains("the history ecosystem stops at the workspace crash"),
        "{message}"
    );
}
