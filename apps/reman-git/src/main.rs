use std::process::ExitCode;

use reman_git::GitWorker;

fn main() -> ExitCode {
    GitWorker::create().serve()
}
