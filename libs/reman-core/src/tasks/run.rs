use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use reman_es_core::PathExt;

use super::Step;

pub struct RunOptions {
    pub dry_run: bool,
    pub fail_fast: bool,
}

impl RunOptions {
    pub fn run(&self, root: &Path, steps: &[Step]) -> Result<()> {
        let mut failures = Vec::new();

        for step in steps {
            println!(
                "== {} ({})",
                step.label,
                if step.cwd.as_os_str().is_empty() {
                    ".".to_owned()
                } else {
                    step.cwd.to_slash()
                }
            );
            println!("$ {}", step.command);

            if self.dry_run {
                continue;
            }

            let status = step.shell_command(root).status().with_context(|| {
                format!("running `sh -c {}`; `sh` must be on PATH", step.command)
            })?;

            if !status.success() {
                if self.fail_fast {
                    bail!("{} failed: {}", step.label, step.command);
                }

                failures.push(step.label.clone());
            }
        }

        if !failures.is_empty() {
            bail!("{} task(s) failed: {}", failures.len(), failures.join(", "));
        }

        Ok(())
    }
}

impl Step {
    fn shell_command(&self, root: &Path) -> Command {
        let mut command = Command::new("sh");

        command
            .arg("-c")
            .arg(&self.command)
            .current_dir(root.join(&self.cwd));

        // Commands run reman again through `REMAN`: on Windows, a nested `cargo run` of reman fails, since Cargo
        // can't replace the running executable.
        if let Ok(reman) = std::env::current_exe() {
            command.env("REMAN", reman);
        }

        command.envs(&self.env);

        command
    }
}
