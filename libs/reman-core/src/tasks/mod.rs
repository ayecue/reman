mod instance;
mod run;

use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::Result;
use indexmap::IndexMap;
use instance::Instance;
pub use run::RunOptions;

use crate::language::Language;
use crate::repository::Repository;

pub const INSTALL: &str = "install";
pub const LINT: &str = "lint";
pub const TESTS: [&str; 2] = ["unit", "integration"];
pub const GENERATE: [&str; 2] = ["generate", "build"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Run,
    Fix,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub label: String,
    pub command: String,
    pub cwd: PathBuf,
    pub env: IndexMap<String, String>,
}

pub struct Selection<'a> {
    pub mode: Mode,
    pub suites: &'a [String],
    pub tasks: &'a [String],
    pub languages: &'a [Language],
    pub coverage: Option<&'a BTreeSet<usize>>,
}

impl Selection<'_> {
    pub fn steps(&self, repository: &Repository) -> Result<Vec<Step>> {
        let mut step_candidates = Vec::new();

        for instance in Instance::find_all(repository)? {
            if let Some(command) = instance.command(self)
                && let Some(step) = instance.step(repository, command, self.coverage)?
            {
                step_candidates.push((instance, step));
            }
        }

        let mut steps = Vec::with_capacity(step_candidates.len());

        while !step_candidates.is_empty() {
            let ready = step_candidates.iter().position(|(instance, _)| {
                !step_candidates
                    .iter()
                    .any(|(other, _)| instance.runs_after(&other.key))
            });
            let (_, step) = step_candidates.remove(ready.unwrap_or(0));

            steps.push(step);
        }

        Ok(steps)
    }
}
