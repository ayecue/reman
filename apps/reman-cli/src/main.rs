use std::process::ExitCode;

use reman_cli::Cli;

fn main() -> ExitCode {
    Cli::execute(Cli::builder())
}
