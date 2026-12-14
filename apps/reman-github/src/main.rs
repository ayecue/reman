use std::process::ExitCode;

use reman_github::GitHubWorker;

fn main() -> ExitCode {
    GitHubWorker::create().serve()
}
