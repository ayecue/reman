use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use reman_protocol_client::worker_client::DescribeResponse;
use reman_schema::reman;
use serde::{Deserialize, Serialize};

use super::credential::CredentialSet;
use super::kind::WorkerKind;

/// Persisted so installed workers need not start for discovery.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerDescription {
    /// Protocol names and versions as `<major>.<minor>`.
    pub protocols: BTreeMap<String, String>,
    #[serde(default)]
    pub ecosystems: Vec<EcosystemDescription>,
    #[serde(default)]
    pub package_managers: Vec<PackageManagerDescription>,
    #[serde(default)]
    pub registries: Vec<CredentialDescription>,
    #[serde(default)]
    pub version_controls: Vec<String>,
    #[serde(default)]
    pub hosts: Vec<CredentialDescription>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EcosystemDescription {
    pub name: String,
    pub prefix: String,
    pub version_source: VersionSource,
    pub discovery: bool,
    /// In the format of `reman.toml`.
    pub task_defaults: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VersionSource {
    Manifest,
    History,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PackageManagerDescription {
    pub name: String,
    pub ecosystem: String,
    pub build_folders: Vec<String>,
    pub lock_files: bool,
    pub registry: Option<String>,
    /// In the format of `reman.toml`.
    pub task_defaults: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialDescription {
    pub name: String,
    pub token_variables: Vec<String>,
    /// Origins to which reman may send the token.
    pub token_origins: Vec<String>,
    /// The `Authorization` value, with `{token}` as the token placeholder.
    pub authorization: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// Registry variables that authenticate upload commands through CI identity without a token.
    pub identity_variables: Vec<String>,
}

impl WorkerDescription {
    pub const FILE_NAME: &str = "description.json";

    pub fn read(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;

        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Replaces the file atomically because other processes may read it concurrently.
    pub fn write(&self, path: &Path) -> Result<()> {
        let mut draft = path.as_os_str().to_owned();

        draft.push(format!(".draft-{}", std::process::id()));

        std::fs::write(&draft, serde_json::to_string_pretty(self)? + "\n")
            .with_context(|| format!("writing {}", path.display()))?;

        std::fs::rename(&draft, path).with_context(|| format!("writing {}", path.display()))
    }

    /// Names without their kind's protocol are invalid.
    pub fn from_response(response: DescribeResponse) -> Result<Self> {
        let protocols = response
            .protocols
            .iter()
            .map(|protocol| {
                (
                    protocol.name.clone(),
                    format!("{}.{}", protocol.major, protocol.minor),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let description = WorkerDescription {
            protocols,
            ecosystems: response
                .ecosystems
                .into_iter()
                .map(|description| EcosystemDescription {
                    name: description.name,
                    prefix: description.prefix,
                    version_source: match description.version_source {
                        reman::VersionSource::Manifest => VersionSource::Manifest,
                        reman::VersionSource::History => VersionSource::History,
                    },
                    discovery: description.discovery,
                    task_defaults: description.task_defaults,
                })
                .collect(),
            package_managers: response
                .package_managers
                .into_iter()
                .map(|description| PackageManagerDescription {
                    name: description.name,
                    ecosystem: description.ecosystem,
                    build_folders: description.build_folders,
                    lock_files: description.lock_files,
                    registry: description.registry,
                    task_defaults: description.task_defaults,
                })
                .collect(),
            registries: response
                .registries
                .into_iter()
                .map(|description| CredentialDescription {
                    name: description.name,
                    token_variables: description.token_variables,
                    token_origins: description.token_origins,
                    authorization: description.authorization,
                    identity_variables: description.identity_variables,
                })
                .collect(),
            version_controls: response.version_controls,
            hosts: response
                .hosts
                .into_iter()
                .map(|description| CredentialDescription {
                    name: description.name,
                    token_variables: description.token_variables,
                    token_origins: description.token_origins,
                    authorization: description.authorization,
                    identity_variables: Vec::new(),
                })
                .collect(),
        };

        for kind in WorkerKind::ALL {
            if !description.names(kind).is_empty() && !description.serves(kind) {
                bail!(
                    "it names {} {}, but doesn't describe the protocol {}",
                    kind,
                    description.names(kind).join(", "),
                    kind.protocol()
                );
            }
        }

        Ok(description)
    }

    /// Whether the worker has the messages that the kind's protocol added in `minor`.
    pub fn serves_minor(&self, kind: WorkerKind, minor: u16) -> bool {
        self.protocols
            .get(kind.protocol())
            .and_then(|version| version.split_once('.'))
            .and_then(|(_, served)| served.parse::<u16>().ok())
            .is_some_and(|served| served >= minor)
    }

    pub fn serves(&self, kind: WorkerKind) -> bool {
        self.protocols.contains_key(kind.protocol())
    }

    pub fn kinds(&self) -> Vec<WorkerKind> {
        WorkerKind::ALL
            .into_iter()
            .filter(|kind| self.serves(*kind))
            .collect()
    }

    pub fn names(&self, kind: WorkerKind) -> Vec<&str> {
        match kind {
            WorkerKind::Ecosystem => self
                .ecosystems
                .iter()
                .map(|description| description.name.as_str())
                .collect(),
            WorkerKind::PackageManager => self
                .package_managers
                .iter()
                .map(|description| description.name.as_str())
                .collect(),
            WorkerKind::Registry => self
                .registries
                .iter()
                .map(|description| description.name.as_str())
                .collect(),
            WorkerKind::VersionControl => {
                self.version_controls.iter().map(String::as_str).collect()
            }
            WorkerKind::Host => self
                .hosts
                .iter()
                .map(|description| description.name.as_str())
                .collect(),
        }
    }

    pub fn declare_credentials(&self, worker: usize, credentials: &CredentialSet) -> Result<()> {
        for description in &self.registries {
            credentials.declare(worker, WorkerKind::Registry, description)?;
        }

        for description in &self.hosts {
            credentials.declare(worker, WorkerKind::Host, description)?;
        }

        Ok(())
    }

    pub fn token_variables(&self) -> impl Iterator<Item = &str> {
        self.registries
            .iter()
            .chain(&self.hosts)
            .flat_map(|description| description.token_variables.iter().map(String::as_str))
    }
}
