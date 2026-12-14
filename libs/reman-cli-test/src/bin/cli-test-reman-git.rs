use std::process::ExitCode;

fn main() -> ExitCode {
    reman_git::GitWorker::create().serve()
}
