use std::process::ExitCode;

use reman_typescript::TypescriptWorker;

fn main() -> ExitCode {
    TypescriptWorker::create().serve()
}
