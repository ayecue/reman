use reman_protocol_client::ecosystem_client::{self, CheckOptions};
use reman_schema::reman::Options;
use reman_worker_manager::WorkerKind;
use reman_worker_test_support::TestWorker;

#[test]
fn should_serve_dotnet() {
    let worker = TestWorker::start("reman-dotnet", env!("CARGO_BIN_EXE_reman-dotnet"));

    assert_eq!(
        worker.list_protocols(),
        [
            "reman-ecosystem 1.0",
            "reman-package-manager 1.0",
            "reman-registry 1.0"
        ]
    );

    assert_eq!(
        worker.list_names(),
        [
            (WorkerKind::Ecosystem, vec!["dotnet".to_owned()]),
            (WorkerKind::PackageManager, vec!["dotnet".to_owned()]),
            (WorkerKind::Registry, vec!["nuget".to_owned()]),
        ]
    );
}

#[test]
fn should_name_an_option_the_ecosystem_doesnt_read() {
    let worker = TestWorker::start("reman-dotnet", env!("CARGO_BIN_EXE_reman-dotnet"));

    let response = worker
        .connection
        .call::<ecosystem_client::Reman, _, _>(CheckOptions {
            ecosystem: "dotnet".into(),
            options: Options {
                text: "colour = \"blue\"\n".to_owned(),
            },
        })
        .unwrap()
        .ok()
        .unwrap();

    assert_eq!(response.problem.as_deref(), Some("unknown key `colour`"));
}
