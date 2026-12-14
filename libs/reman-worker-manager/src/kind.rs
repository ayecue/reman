use std::fmt;

use anyhow::{Result, bail};
use duplex_core::{Peer, Protocol, Version};
use reman_protocol_client::{
    ecosystem_client, host_client, package_manager_client, registry_client, vcs_client,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkerKind {
    Ecosystem,
    PackageManager,
    Registry,
    VersionControl,
    Host,
}

impl WorkerKind {
    pub const ALL: [WorkerKind; 5] = [
        WorkerKind::Ecosystem,
        WorkerKind::PackageManager,
        WorkerKind::Registry,
        WorkerKind::VersionControl,
        WorkerKind::Host,
    ];

    pub fn key(self) -> &'static str {
        match self {
            WorkerKind::Ecosystem => "ecosystem",
            WorkerKind::PackageManager => "package-manager",
            WorkerKind::Registry => "registry",
            WorkerKind::VersionControl => "version-control",
            WorkerKind::Host => "host",
        }
    }

    pub fn parse(key: &str) -> Result<Self> {
        match Self::ALL.into_iter().find(|kind| kind.key() == key) {
            Some(kind) => Ok(kind),
            None => bail!("`{key}` is no kind of worker"),
        }
    }

    pub fn protocol(self) -> &'static str {
        self.version_info().0
    }

    /// The protocol version this reman supports.
    pub fn version(self) -> Version {
        self.version_info().1
    }

    fn version_info(self) -> (&'static str, Version) {
        match self {
            WorkerKind::Ecosystem => Self::peer_info::<ecosystem_client::Reman>(),
            WorkerKind::PackageManager => Self::peer_info::<package_manager_client::Reman>(),
            WorkerKind::Registry => Self::peer_info::<registry_client::Reman>(),
            WorkerKind::VersionControl => Self::peer_info::<vcs_client::Reman>(),
            WorkerKind::Host => Self::peer_info::<host_client::Reman>(),
        }
    }

    fn peer_info<P: Peer>() -> (&'static str, Version) {
        (
            <P::Protocol as Protocol>::CHANNEL,
            <P::Protocol as Protocol>::VERSION,
        )
    }

    pub fn find_protocol(protocol: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.protocol() == protocol)
    }
}

impl fmt::Display for WorkerKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            WorkerKind::Ecosystem => "ecosystem",
            WorkerKind::PackageManager => "package manager",
            WorkerKind::Registry => "registry",
            WorkerKind::VersionControl => "version control",
            WorkerKind::Host => "host",
        })
    }
}
