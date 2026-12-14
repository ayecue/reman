use std::path::PathBuf;

use crate::PathExt;

/// reman invokes `program` directly; `folder` is relative to the repository root.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Command {
    pub program: String,
    pub arguments: Vec<Argument>,
    /// Overrides reman's environment.
    pub environment: Vec<(String, String)>,
    pub folder: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Argument {
    Text(String),
    /// Environment variable resolved at execution.
    Variable(String),
}

impl Command {
    pub fn new(program: &str, folder: PathBuf) -> Self {
        Command {
            program: program.to_owned(),
            arguments: Vec::new(),
            environment: Vec::new(),
            folder,
        }
    }

    pub fn argument(mut self, text: impl Into<String>) -> Self {
        self.arguments.push(Argument::Text(text.into()));

        self
    }

    pub fn arguments(mut self, texts: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.arguments
            .extend(texts.into_iter().map(|text| Argument::Text(text.into())));

        self
    }

    pub fn variable(mut self, name: &str) -> Self {
        self.arguments.push(Argument::Variable(name.to_owned()));

        self
    }

    pub fn environment(mut self, name: &str, value: &str) -> Self {
        self.environment.push((name.to_owned(), value.to_owned()));

        self
    }

    pub fn format(&self) -> String {
        self.environment
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .chain([self.program.clone()])
            .chain(self.arguments.iter().map(|argument| match argument {
                Argument::Text(text) => text.clone(),
                Argument::Variable(name) => format!("${name}"),
            }))
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn describe_folder(&self) -> String {
        match self.folder.to_slash() {
            folder if folder.is_empty() => ".".to_owned(),
            folder => folder,
        }
    }
}
