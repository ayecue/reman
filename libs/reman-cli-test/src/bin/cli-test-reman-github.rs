use std::process::ExitCode;

fn main() -> ExitCode {
    reman_github::GitHubWorker::create().serve()
}
