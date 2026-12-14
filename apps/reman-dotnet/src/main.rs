use std::process::ExitCode;

use reman_dotnet::DotnetWorker;

fn main() -> ExitCode {
    DotnetWorker::create().serve()
}
