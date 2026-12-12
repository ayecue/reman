use anyhow::{Context, Result};
use reman_es_core::{DefaultTaskTable, VersionSource};
use reman_worker_protocol::client::WorkerDescription;

pub struct Description {
    pub ecosystems: Vec<EcosystemEntry>,
    pub package_managers: Vec<PackageManagerEntry>,
}

#[derive(Clone)]
pub struct EcosystemEntry {
    pub name: String,
    pub prefix: String,
    pub version_source: VersionSource,
    pub discovery: bool,
    pub task_defaults: DefaultTaskTable,
}

#[derive(Clone)]
pub struct PackageManagerEntry {
    pub name: String,
    pub ecosystem: String,
    pub build_folders: Vec<String>,
    pub lock_files: bool,
    pub task_defaults: DefaultTaskTable,
}

impl Description {
    pub fn new(description: WorkerDescription) -> Result<Self> {
        let mut ecosystems = Vec::new();
        let mut package_managers = Vec::new();

        for ecosystem in description.ecosystems {
            ecosystems.push(EcosystemEntry {
                task_defaults: DefaultTaskTable::parse(&ecosystem.task_defaults)
                    .with_context(|| ecosystem.name.clone())?,
                prefix: ecosystem.prefix,
                version_source: ecosystem.version_source.into_source(),
                discovery: ecosystem.discovery,
                name: ecosystem.name,
            });
        }

        for manager in description.package_managers {
            package_managers.push(PackageManagerEntry {
                task_defaults: DefaultTaskTable::parse(&manager.task_defaults)
                    .with_context(|| manager.name.clone())?,
                ecosystem: manager.ecosystem,
                build_folders: manager.build_folders,
                lock_files: manager.lock_files,
                name: manager.name,
            });
        }

        Ok(Description {
            ecosystems,
            package_managers,
        })
    }

    pub fn find_ecosystem(&self, name: &str) -> Option<&EcosystemEntry> {
        self.ecosystems
            .iter()
            .find(|ecosystem| ecosystem.name == name)
    }

    pub fn find_package_manager(&self, name: &str) -> Option<&PackageManagerEntry> {
        self.package_managers
            .iter()
            .find(|manager| manager.name == name)
    }
}
