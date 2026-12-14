use reman_protocol_client::host_client::{self, FindRepository};
use reman_worker_manager::WorkerKind;
use reman_worker_test_support::TestWorker;

#[test]
fn should_serve_github_with_its_token_origins() {
    let worker = TestWorker::start("reman-github", env!("CARGO_BIN_EXE_reman-github"));
    let description = worker.describe();

    assert_eq!(worker.list_protocols(), ["reman-host 1.0"]);

    assert_eq!(
        worker.list_names(),
        [(WorkerKind::Host, vec!["github".to_owned()])]
    );
    assert_eq!(
        description.hosts[0].token_origins,
        ["https://api.github.com", "https://uploads.github.com"]
    );
    assert_eq!(description.hosts[0].authorization, "Bearer {token}");
}

#[test]
fn should_find_the_repository_of_a_remote() {
    let worker = TestWorker::start("reman-github", env!("CARGO_BIN_EXE_reman-github"));

    let response = worker
        .connection
        .call::<host_client::Reman, _, _>(FindRepository {
            host: "github".into(),
            remote_url: "git@github.com:ayecue/reman.git".into(),
        })
        .unwrap()
        .ok()
        .unwrap();

    assert_eq!(response.repository.as_deref(), Some("ayecue/reman"));
}
