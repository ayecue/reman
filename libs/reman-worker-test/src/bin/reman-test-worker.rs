use std::process::ExitCode;

use reman_es_rust::Rust;
use reman_pm_cargo::Cargo;
use reman_worker::Worker;
use reman_worker_test::HistoryFake;

fn main() -> ExitCode {
    Worker::new()
        .ecosystem(Rust)
        .package_manager(Cargo)
        .ecosystem(HistoryFake)
        .serve()
}
