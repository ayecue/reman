use std::path::PathBuf;

use reman_es_core::{PathExt, SlashPath};

use super::reman::{
    Argument, Command, Dependency, EnvironmentVariable, FileWrite, Package, Reference, Scope,
    Target, VersionChange, VersionSource,
};

pub struct VersionChangeRecord {
    pub package: reman_es_core::Package,
    pub previous: String,
    pub version: String,
    pub workspaces: Vec<PathBuf>,
}

impl VersionChangeRecord {
    pub fn as_change(&self) -> reman_es_core::VersionChange<'_> {
        reman_es_core::VersionChange {
            package: &self.package,
            previous: &self.previous,
            version: &self.version,
            workspaces: &self.workspaces,
        }
    }
}

impl Package {
    pub fn from_package(package: &reman_es_core::Package) -> Self {
        Package {
            name: package.name.clone(),
            path: package.path.to_slash(),
            version: package.version.clone(),
            version_group: package.version_group.clone(),
            dependencies: package
                .dependencies
                .iter()
                .map(|dependency| Dependency {
                    target: match &dependency.target {
                        reman_es_core::Target::Path(path) => Target::Path {
                            path: path.to_slash(),
                        },
                        reman_es_core::Target::Name(name) => Target::Name { name: name.clone() },
                    },
                    scope: Scope::from_scope(dependency.scope),
                })
                .collect(),
            references: package
                .references
                .iter()
                .map(|reference| Reference {
                    path: reference.path.to_slash(),
                    scope: Scope::from_scope(reference.scope),
                    source: reference.source.to_slash(),
                })
                .collect(),
            is_private: package.is_private,
            binary: package.binary,
            library: package.library,
        }
    }

    pub fn into_package(self) -> reman_es_core::Package {
        reman_es_core::Package {
            name: self.name,
            path: self.path.to_native_path(),
            version: self.version,
            version_group: self.version_group,
            dependencies: self
                .dependencies
                .into_iter()
                .map(|dependency| reman_es_core::Dependency {
                    target: match dependency.target {
                        Target::Path { path } => reman_es_core::Target::Path(path.to_native_path()),
                        Target::Name { name } => reman_es_core::Target::Name(name),
                    },
                    scope: dependency.scope.into_scope(),
                })
                .collect(),
            references: self
                .references
                .into_iter()
                .map(|reference| reman_es_core::Reference {
                    path: reference.path.to_native_path(),
                    scope: reference.scope.into_scope(),
                    source: reference.source.to_native_path(),
                })
                .collect(),
            is_private: self.is_private,
            binary: self.binary,
            library: self.library,
        }
    }
}

impl Scope {
    pub fn from_scope(scope: reman_es_core::Scope) -> Self {
        match scope {
            reman_es_core::Scope::Normal => Scope::Normal,
            reman_es_core::Scope::Dev => Scope::Dev,
        }
    }

    pub fn into_scope(self) -> reman_es_core::Scope {
        match self {
            Scope::Normal => reman_es_core::Scope::Normal,
            Scope::Dev => reman_es_core::Scope::Dev,
        }
    }
}

impl VersionSource {
    pub fn from_source(source: reman_es_core::VersionSource) -> Self {
        match source {
            reman_es_core::VersionSource::Manifest => VersionSource::Manifest,
            reman_es_core::VersionSource::History => VersionSource::History,
        }
    }

    pub fn into_source(self) -> reman_es_core::VersionSource {
        match self {
            VersionSource::Manifest => reman_es_core::VersionSource::Manifest,
            VersionSource::History => reman_es_core::VersionSource::History,
        }
    }
}

impl VersionChange {
    pub fn from_change(change: &reman_es_core::VersionChange<'_>) -> Self {
        VersionChange {
            package: Package::from_package(change.package),
            previous: change.previous.to_owned(),
            version: change.version.to_owned(),
            workspaces: change
                .workspaces
                .iter()
                .map(|workspace| workspace.to_slash())
                .collect(),
        }
    }

    pub fn into_record(self) -> VersionChangeRecord {
        VersionChangeRecord {
            package: self.package.into_package(),
            previous: self.previous,
            version: self.version,
            workspaces: self
                .workspaces
                .iter()
                .map(|workspace| workspace.to_native_path())
                .collect(),
        }
    }
}

impl FileWrite {
    pub fn from_write((path, text): (PathBuf, String)) -> Self {
        FileWrite {
            path: path.to_slash(),
            text,
        }
    }

    pub fn into_write(self) -> (PathBuf, String) {
        (self.path.to_native_path(), self.text)
    }
}

impl Command {
    pub fn from_command(command: reman_es_core::Command) -> Self {
        Command {
            program: command.program,
            arguments: command
                .arguments
                .into_iter()
                .map(|argument| match argument {
                    reman_es_core::Argument::Text(text) => Argument::Text(text),
                    reman_es_core::Argument::Variable(name) => Argument::Variable(name),
                })
                .collect(),
            environment: command
                .environment
                .into_iter()
                .map(|(name, value)| EnvironmentVariable { name, value })
                .collect(),
            folder: command.folder.to_slash(),
        }
    }

    pub fn into_command(self) -> reman_es_core::Command {
        reman_es_core::Command {
            program: self.program,
            arguments: self
                .arguments
                .into_iter()
                .map(|argument| match argument {
                    Argument::Text(text) => reman_es_core::Argument::Text(text),
                    Argument::Variable(name) => reman_es_core::Argument::Variable(name),
                })
                .collect(),
            environment: self
                .environment
                .into_iter()
                .map(|variable| (variable.name, variable.value))
                .collect(),
            folder: self.folder.to_native_path(),
        }
    }
}
