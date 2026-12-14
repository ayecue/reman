use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};

use super::catalog::{Catalog, CatalogWorker};
use super::lock::{LockedWorker, WorkerLock};
use super::store::WorkerStore;

pub struct WorkerUpdate {
    pub lock: WorkerLock,
    pub report: Vec<String>,
}

impl WorkerUpdate {
    const CATALOG_LIMIT: u64 = 1 << 20;

    pub fn fetch(catalogs: &BTreeMap<String, String>) -> Result<BTreeMap<String, Catalog>> {
        catalogs
            .iter()
            .map(|(name, url)| {
                let bytes = WorkerStore::download(url, Self::CATALOG_LIMIT)
                    .with_context(|| format!("the catalog {name}"))?;
                let text = String::from_utf8(bytes)
                    .with_context(|| format!("the catalog {name}, {url}, is no UTF-8"))?;
                let catalog =
                    Catalog::parse(&text).with_context(|| format!("the catalog {name}, {url}"))?;

                Ok((name.clone(), catalog))
            })
            .collect()
    }

    /// Selects the newest compatible version; `names` limits changes to those workers.
    pub fn choose(
        urls: &BTreeMap<String, String>,
        catalogs: &BTreeMap<String, Catalog>,
        previous: &WorkerLock,
        names: &[String],
    ) -> Result<Self> {
        let mut report = Vec::new();
        let mut offers = BTreeMap::<String, (String, CatalogWorker)>::new();

        for (catalog_name, catalog) in catalogs {
            let mut versions = BTreeMap::<&str, Vec<&CatalogWorker>>::new();

            for worker in &catalog.workers {
                versions.entry(&worker.name).or_default().push(worker);
            }

            for (name, mut workers) in versions {
                workers.sort_by_key(|worker| std::cmp::Reverse(worker.semver()));

                let Some(worker) = workers
                    .iter()
                    .find(|worker| worker.find_incompatibility().is_none())
                else {
                    let newest = workers[0];

                    report.push(format!(
                        "{name}: skipped, no version of it in the catalog {catalog_name} suits this reman ({} {}: {})",
                        name,
                        newest.version,
                        newest
                            .find_incompatibility()
                            .expect("no version is compatible")
                    ));

                    continue;
                };

                if let Some((other, _)) = offers.get(name) {
                    bail!(
                        "the catalogs {other} and {catalog_name} both offer the worker {name}: remove one of them from [catalogs] of reman.toml"
                    );
                }

                offers.insert(name.to_owned(), (catalog_name.clone(), (*worker).clone()));
            }
        }

        for name in names {
            if !offers.contains_key(name) {
                bail!("no catalog of [catalogs] offers a worker {name} that suits this reman");
            }
        }

        let mut lock = WorkerLock {
            catalogs: urls.clone(),
            ..WorkerLock::new()
        };

        for (name, worker) in &previous.workers {
            let retain_previous =
                !names.is_empty() && !names.contains(name) && urls.contains_key(&worker.catalog);

            if retain_previous {
                lock.workers.insert(name.clone(), worker.clone());
            } else if !offers.contains_key(name) {
                report.push(format!("{name} {}: removed", worker.version));
            }
        }

        for (name, (catalog, worker)) in offers {
            if !names.is_empty() && !names.contains(&name) {
                continue;
            }

            report.push(match previous.workers.get(&name) {
                Some(previous_worker) if previous_worker.version == worker.version => {
                    format!("{name} {}", worker.version)
                }
                Some(previous_worker) => {
                    format!("{name} {} -> {}", previous_worker.version, worker.version)
                }
                None => format!("{name} {}", worker.version),
            });
            lock.workers
                .insert(name, LockedWorker::new(&catalog, &worker));
        }

        Self::check_names(&lock)?;

        Ok(WorkerUpdate { lock, report })
    }

    /// Rejects duplicate served names within each kind.
    fn check_names(lock: &WorkerLock) -> Result<()> {
        let mut owners = BTreeMap::<(&str, &str), &str>::new();

        for (worker_name, worker) in &lock.workers {
            for (kind, names) in &worker.serves {
                for name in names {
                    if let Some(other) = owners.insert((kind, name), worker_name) {
                        bail!(
                            "the workers {other} ({}) and {worker_name} ({}) both serve the {kind} `{name}`: remove one of their catalogs from [catalogs] of reman.toml",
                            lock.workers[other].catalog,
                            worker.catalog
                        );
                    }
                }
            }
        }

        Ok(())
    }
}
