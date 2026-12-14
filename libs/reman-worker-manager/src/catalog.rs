use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::file_url::FileUrl;
use super::kind::WorkerKind;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub format: u32,
    pub workers: Vec<CatalogWorker>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogWorker {
    pub name: String,
    pub version: String,
    pub protocols: BTreeMap<String, String>,
    pub serves: BTreeMap<String, Vec<String>>,
    pub targets: BTreeMap<String, WorkerBinary>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerBinary {
    pub url: String,
    /// 64 lowercase hexadecimal digits.
    pub sha256: String,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Incompatibility {
    UnknownProtocol(String),
    UnknownKind(String),
    Version {
        protocol: String,
        version: String,
        reman_version: String,
    },
}

impl Catalog {
    pub const FILE_NAME: &str = "reman-catalog.json";
    pub const FORMAT: u32 = 1;

    pub fn parse(text: &str) -> Result<Self> {
        let catalog: Catalog = serde_json::from_str(text)?;

        if catalog.format != Self::FORMAT {
            bail!(
                "format {} is unknown to this reman, which reads format {}",
                catalog.format,
                Self::FORMAT
            );
        }

        for worker in &catalog.workers {
            worker
                .check()
                .with_context(|| format!("the worker {} {}", worker.name, worker.version))?;
        }

        Ok(catalog)
    }

    pub fn render(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }
}

impl CatalogWorker {
    fn check(&self) -> Result<()> {
        semver::Version::parse(&self.version)
            .with_context(|| format!("`{}` is not a semver version", self.version))?;

        if self.targets.is_empty() {
            bail!("lists no targets");
        }

        for (target, binary) in &self.targets {
            binary
                .check()
                .with_context(|| format!("the binary for {target}"))?;
        }

        for (protocol, version) in &self.protocols {
            ProtocolVersion::parse(version)
                .with_context(|| format!("the version of {protocol}"))?;
        }

        Ok(())
    }

    pub fn semver(&self) -> semver::Version {
        semver::Version::parse(&self.version).expect("parsing checks the version")
    }

    /// Compatibility requires a matching protocol major and a protocol for every served kind.
    pub fn find_incompatibility(&self) -> Option<Incompatibility> {
        for (protocol, version) in &self.protocols {
            let Some(kind) = WorkerKind::find_protocol(protocol) else {
                return Some(Incompatibility::UnknownProtocol(protocol.clone()));
            };
            let reman_version = kind.version();

            let version_major = ProtocolVersion::parse(version)
                .expect("parsing checks the protocol versions")
                .major;

            if version_major != reman_version.major {
                return Some(Incompatibility::Version {
                    protocol: protocol.clone(),
                    version: version.clone(),
                    reman_version: format!("{}.{}", reman_version.major, reman_version.minor),
                });
            }
        }

        for key in self.serves.keys() {
            match WorkerKind::parse(key) {
                Ok(kind) if self.protocols.contains_key(kind.protocol()) => {}
                Ok(kind) => {
                    return Some(Incompatibility::UnknownProtocol(kind.protocol().to_owned()));
                }
                Err(_) => return Some(Incompatibility::UnknownKind(key.clone())),
            }
        }

        None
    }
}

impl WorkerBinary {
    pub fn check(&self) -> Result<()> {
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            bail!("`{}` is not a lowercase hexadecimal SHA-256", self.sha256);
        }

        Self::check_url(&self.url)?;
        self.file_name()?;

        Ok(())
    }

    /// Permits HTTPS, local HTTP, and `file://` URLs on this machine.
    pub fn check_url(url: &str) -> Result<()> {
        if url.starts_with("https://") {
            return Ok(());
        }

        if FileUrl::is_file_url(url) {
            return FileUrl::to_path(url).map(|_| ());
        }

        let Some(address) = url.strip_prefix("http://") else {
            bail!("`{url}` is not an HTTPS or file:// URL");
        };
        let authority = address.split('/').next().unwrap_or_default();
        let host = match authority.strip_prefix('[') {
            Some(ipv6) => ipv6.split(']').next().unwrap_or_default(),
            None => authority.split(':').next().unwrap_or_default(),
        };

        if !matches!(host, "localhost" | "127.0.0.1" | "::1") {
            bail!("`{url}` is not an HTTPS URL; HTTP is for the local host only");
        }

        Ok(())
    }

    pub fn file_name(&self) -> Result<&str> {
        let path = self.url.split(['?', '#']).next().unwrap_or_default();
        let name = path.rsplit('/').next().unwrap_or_default();

        if name.is_empty() || name == "." || name == ".." || name.contains('\\') {
            bail!("`{}` names no file", self.url);
        }

        Ok(name)
    }
}

/// A catalog protocol version in `major.minor` format.
pub struct ProtocolVersion {
    pub major: u16,
}

impl ProtocolVersion {
    pub fn parse(text: &str) -> Result<Self> {
        let invalid = || format!("`{text}` is not `major.minor`");
        let (major, minor) = text.split_once('.').with_context(invalid)?;

        minor.parse::<u16>().with_context(invalid)?;

        Ok(ProtocolVersion {
            major: major.parse().with_context(invalid)?,
        })
    }
}

impl std::fmt::Display for Incompatibility {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Incompatibility::UnknownProtocol(protocol) => {
                write!(formatter, "it speaks {protocol}, which this reman doesn't")
            }
            Incompatibility::UnknownKind(kind) => {
                write!(
                    formatter,
                    "it serves the kind `{kind}`, which this reman doesn't know"
                )
            }
            Incompatibility::Version {
                protocol,
                version,
                reman_version,
            } => write!(
                formatter,
                "it speaks {protocol} {version}, and this reman speaks {reman_version}"
            ),
        }
    }
}
