use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::catalog::{CatalogWorker, WorkerBinary};
use super::kind::WorkerKind;

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerLock {
    pub format: u32,
    #[serde(default)]
    pub catalogs: BTreeMap<String, String>,
    #[serde(default)]
    pub workers: BTreeMap<String, LockedWorker>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LockedWorker {
    pub catalog: String,
    pub version: String,
    pub protocols: BTreeMap<String, String>,
    pub serves: BTreeMap<String, Vec<String>>,
    pub targets: BTreeMap<String, WorkerBinary>,
}

impl WorkerLock {
    pub const FILE_NAME: &str = "reman.lock";
    pub const FORMAT: u32 = 2;
    const HEADER: &str = "# Written by `reman workers update`; `reman workers install` downloads the workers it pins.\n\n";

    pub fn new() -> Self {
        WorkerLock {
            format: Self::FORMAT,
            ..Self::default()
        }
    }

    pub fn read(root: &Path) -> Result<Self> {
        let path = root.join(Self::FILE_NAME);

        if !path.exists() {
            bail!(
                "{} has no {}: `reman workers update` writes it and `reman workers install` installs its workers",
                root.display(),
                Self::FILE_NAME
            );
        }

        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;

        Self::parse(&text).with_context(|| format!("parsing {}", Self::FILE_NAME))
    }

    pub fn read_optional(root: &Path) -> Result<Self> {
        if root.join(Self::FILE_NAME).exists() {
            Self::read(root)
        } else {
            Ok(Self::new())
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        let lock: WorkerLock = toml::from_str(text)?;

        if lock.format != Self::FORMAT {
            bail!(
                "format {} is unknown to this reman, which reads format {}",
                lock.format,
                Self::FORMAT
            );
        }

        for (name, worker) in &lock.workers {
            if !lock.catalogs.contains_key(&worker.catalog) {
                bail!(
                    "[workers.{name}] names the catalog `{}`, which [catalogs] lacks",
                    worker.catalog
                );
            }

            for key in worker.serves.keys() {
                WorkerKind::parse(key).with_context(|| format!("[workers.{name}.serves]"))?;
            }

            for (target, binary) in &worker.targets {
                binary
                    .check()
                    .with_context(|| format!("[workers.{name}.targets.{target}]"))?;
            }
        }

        Ok(lock)
    }

    pub fn render(&self) -> Result<String> {
        Ok(format!("{}{}", Self::HEADER, toml::to_string(self)?))
    }

    pub fn write(&self, root: &Path) -> Result<()> {
        let path = root.join(Self::FILE_NAME);

        std::fs::write(&path, self.render()?).with_context(|| format!("writing {}", path.display()))
    }

    pub fn check_catalogs(&self, catalogs: &BTreeMap<String, String>) -> Result<()> {
        if self.catalogs != *catalogs {
            bail!(
                "[catalogs] of reman.toml differs from the catalogs {} was written from: run `reman workers update`",
                Self::FILE_NAME
            );
        }

        Ok(())
    }
}

impl LockedWorker {
    pub fn new(catalog: &str, worker: &CatalogWorker) -> Self {
        LockedWorker {
            catalog: catalog.to_owned(),
            version: worker.version.clone(),
            protocols: worker.protocols.clone(),
            serves: worker.serves.clone(),
            targets: worker.targets.clone(),
        }
    }

    pub fn names(&self, kind: WorkerKind) -> &[String] {
        self.serves.get(kind.key()).map_or(&[], Vec::as_slice)
    }

    pub fn kinds(&self) -> Vec<WorkerKind> {
        WorkerKind::ALL
            .into_iter()
            .filter(|kind| self.serves.contains_key(kind.key()))
            .collect()
    }
}
