use std::process::ExitCode;

use reman_rust::RustWorker;

fn main() -> ExitCode {
    RustWorker::create().serve()
}
