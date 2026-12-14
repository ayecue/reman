use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::catalog::{Catalog, CatalogWorker, WorkerBinary};
use super::connection::{WorkerConnection, WorkerStart};
use super::credential::CredentialSet;
use super::description::WorkerDescription;
use super::store::WorkerStore;

/// Contains `<name>-<target>` binaries and `reman-catalog.json`; each added binary runs to describe itself.
pub struct CatalogFolder {
    path: PathBuf,
    catalog: Catalog,
}

impl CatalogFolder {
    pub fn open(path: &Path) -> Result<Self> {
        let catalog_path = path.join(Catalog::FILE_NAME);
        let catalog = if catalog_path.exists() {
            let text = std::fs::read_to_string(&catalog_path)
                .with_context(|| format!("reading {}", catalog_path.display()))?;

            Catalog::parse(&text).with_context(|| format!("parsing {}", catalog_path.display()))?
        } else {
            Catalog {
                format: Catalog::FORMAT,
                workers: Vec::new(),
            }
        };

        std::fs::create_dir_all(path).with_context(|| format!("creating {}", path.display()))?;

        Ok(CatalogFolder {
            path: path.to_owned(),
            catalog,
        })
    }

    pub fn add(
        &mut self,
        binary: &Path,
        version: &str,
        target: &str,
        url_prefix: &str,
        environment: &[(OsString, OsString)],
    ) -> Result<String> {
        let name = Self::find_name(binary)?;
        let suffix = if target.contains("windows") {
            ".exe"
        } else {
            ""
        };
        let file_name = format!("{name}-{target}{suffix}");
        let bytes =
            std::fs::read(binary).with_context(|| format!("reading {}", binary.display()))?;
        let worker_binary = WorkerBinary {
            url: format!("{url_prefix}{file_name}"),
            sha256: WorkerStore::hash(&bytes),
        };

        worker_binary.check()?;

        let description = Self::describe(&name, binary, environment)?;
        let mut serves = BTreeMap::new();
        let mut protocols = BTreeMap::new();

        for kind in description.kinds() {
            let names = description.names(kind);

            if names.is_empty() {
                continue;
            }

            serves.insert(
                kind.key().to_owned(),
                names.into_iter().map(str::to_owned).collect(),
            );
            protocols.insert(
                kind.protocol().to_owned(),
                description.protocols[kind.protocol()].clone(),
            );
        }

        if serves.is_empty() {
            bail!("{} serves nothing", binary.display());
        }

        let worker = CatalogWorker {
            name: name.clone(),
            version: version.to_owned(),
            protocols,
            serves,
            targets: BTreeMap::from([(target.to_owned(), worker_binary)]),
        };

        self.insert(worker)?;
        std::fs::write(self.path.join(&file_name), &bytes)
            .with_context(|| format!("writing {file_name}"))?;
        std::fs::write(self.path.join(Catalog::FILE_NAME), self.catalog.render()?)
            .with_context(|| format!("writing {}", Catalog::FILE_NAME))?;

        Ok(format!("{name} {version} for {target}: {file_name}"))
    }

    pub fn merge(&mut self, other: &Path) -> Result<Vec<String>> {
        let other = CatalogFolder::open(other)?;
        let mut lines = Vec::new();

        for worker in other.catalog.workers {
            for (target, binary) in &worker.targets {
                let file_name = binary.file_name()?;
                let source = other.path.join(file_name);
                let bytes = std::fs::read(&source)
                    .with_context(|| format!("reading {}", source.display()))?;

                if WorkerStore::hash(&bytes) != binary.sha256 {
                    bail!(
                        "{} doesn't match its SHA-256 in its catalog",
                        source.display()
                    );
                }

                std::fs::write(self.path.join(file_name), &bytes)
                    .with_context(|| format!("writing {file_name}"))?;
                lines.push(format!(
                    "{} {} for {target}: {file_name}",
                    worker.name, worker.version
                ));
            }

            self.insert(worker)?;
        }

        std::fs::write(self.path.join(Catalog::FILE_NAME), self.catalog.render()?)
            .with_context(|| format!("writing {}", Catalog::FILE_NAME))?;

        Ok(lines)
    }

    /// Targets merge only when name, version, protocols and served names match.
    fn insert(&mut self, worker: CatalogWorker) -> Result<()> {
        let Some(existing_worker) = self.catalog.workers.iter_mut().find(|catalog_worker| {
            catalog_worker.name == worker.name && catalog_worker.version == worker.version
        }) else {
            self.catalog.workers.push(worker);
            self.catalog
                .workers
                .sort_by(|a, b| a.name.cmp(&b.name).then(a.version.cmp(&b.version)));

            return Ok(());
        };

        if existing_worker.serves != worker.serves || existing_worker.protocols != worker.protocols
        {
            bail!(
                "{} {} serves differently on another target",
                worker.name,
                worker.version
            );
        }

        existing_worker.targets.extend(worker.targets);

        Ok(())
    }

    fn find_name(binary: &Path) -> Result<String> {
        let name = binary
            .file_name()
            .with_context(|| format!("{} names no file", binary.display()))?
            .to_string_lossy();

        Ok(name.strip_suffix(".exe").unwrap_or(&name).to_owned())
    }

    fn describe(
        name: &str,
        binary: &Path,
        environment: &[(OsString, OsString)],
    ) -> Result<WorkerDescription> {
        let start = WorkerStart::Program {
            path: std::path::absolute(binary)?,
            environment: environment.to_vec(),
        };
        let folder = std::env::temp_dir();
        let connection =
            WorkerConnection::start(name, &start, &folder, 0, &CredentialSet::default())
                .with_context(|| format!("describing {}", binary.display()))?;

        Ok(connection.description().clone())
    }
}
