use std::process::ExitCode;

fn main() -> ExitCode {
    reman_rust::RustWorker::create().serve()
}
