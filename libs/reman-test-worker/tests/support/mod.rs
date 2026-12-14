pub mod channels;
pub mod slow;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use reman_protocol_client::{ecosystem_client, host_client};
use reman_test_support::{FileServer, ServerRequest};
use reman_test_worker::ProbeHost;
use reman_worker_manager::{
    Catalog, CatalogWorker, WorkerBinary, WorkerLock, WorkerManager, WorkerStore, WorkerUpdate,
};
use tempfile::TempDir;

pub struct WorkerFixture {
    pub root: TempDir,
    pub store_folder: TempDir,
    pub server: FileServer,
}

impl WorkerFixture {
    pub const CATALOG: &str = "test";
    pub const WORKER: &str = env!("CARGO_BIN_EXE_reman-test-worker");

    pub fn new() -> Self {
        let fixture = WorkerFixture {
            root: tempfile::tempdir().unwrap(),
            store_folder: tempfile::tempdir().unwrap(),
            server: FileServer::new(),
        };

        fixture
            .server
            .add_file("reman-test-worker", &std::fs::read(Self::WORKER).unwrap());
        fixture.serve_catalog(&[Self::create_worker("1.0.0", "1.0")]);

        fixture
    }

    pub fn store(&self) -> WorkerStore {
        WorkerStore::new(
            self.store_folder.path().to_owned(),
            &WorkerStore::host_target(),
        )
    }

    pub fn root(&self) -> &Path {
        self.root.path()
    }

    pub fn catalog_urls(&self) -> BTreeMap<String, String> {
        BTreeMap::from([(
            Self::CATALOG.to_owned(),
            self.server.url(Catalog::FILE_NAME),
        )])
    }

    pub fn serve_catalog(&self, workers: &[CatalogWorker]) {
        let catalog = Catalog {
            format: Catalog::FORMAT,
            workers: workers
                .iter()
                .map(|worker| {
                    let mut worker = worker.clone();

                    for binary in worker.targets.values_mut() {
                        binary.url = self.server.url(binary.file_name().unwrap());
                    }

                    worker
                })
                .collect(),
        };

        self.server
            .add_file(Catalog::FILE_NAME, catalog.render().unwrap().as_bytes());
    }

    pub fn create_worker(version: &str, protocol: &str) -> CatalogWorker {
        CatalogWorker {
            name: "reman-test-worker".to_owned(),
            version: version.to_owned(),
            protocols: BTreeMap::from([
                ("reman-ecosystem".to_owned(), protocol.to_owned()),
                ("reman-host".to_owned(), protocol.to_owned()),
            ]),
            serves: BTreeMap::from([
                ("ecosystem".to_owned(), vec!["history".to_owned()]),
                ("host".to_owned(), vec!["probe".to_owned()]),
            ]),
            targets: BTreeMap::from([(
                WorkerStore::host_target(),
                WorkerBinary {
                    url: "https://example.com/reman-test-worker".to_owned(),
                    sha256: WorkerStore::hash(&std::fs::read(Self::WORKER).unwrap()),
                },
            )]),
        }
    }

    pub fn create_catalogs(catalogs: &[(&str, Vec<CatalogWorker>)]) -> BTreeMap<String, Catalog> {
        catalogs
            .iter()
            .map(|(name, workers)| {
                (
                    (*name).to_owned(),
                    Catalog {
                        format: Catalog::FORMAT,
                        workers: workers.clone(),
                    },
                )
            })
            .collect()
    }

    pub fn create_urls(names: &[&str]) -> BTreeMap<String, String> {
        names
            .iter()
            .map(|name| {
                (
                    (*name).to_owned(),
                    format!("https://example.com/{name}.json"),
                )
            })
            .collect()
    }

    pub fn update(&self) -> WorkerLock {
        let urls = self.catalog_urls();
        let catalogs = WorkerUpdate::fetch(&urls).unwrap();

        WorkerUpdate::choose(&urls, &catalogs, &WorkerLock::new(), &[])
            .unwrap()
            .lock
    }

    pub fn install(&self, lock: &WorkerLock) -> Vec<String> {
        self.store()
            .install(
                lock,
                self.root(),
                &Self::create_environment(&[(ProbeHost::ORIGINS_VARIABLE, &self.server.base_url)]),
            )
            .unwrap()
    }

    pub fn open(&self, lock: &WorkerLock, variables: &[(&str, &str)]) -> WorkerManager {
        WorkerManager::open(
            self.root(),
            &self.store(),
            lock,
            Self::create_environment(variables),
        )
        .unwrap()
    }

    pub fn create_environment(variables: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        std::env::vars_os()
            .chain(
                variables
                    .iter()
                    .map(|(name, value)| (OsString::from(name), OsString::from(value))),
            )
            .collect()
    }

    pub fn binary_path(&self, lock: &WorkerLock) -> PathBuf {
        let (name, worker) = lock.workers.first_key_value().unwrap();

        self.store().binary_path(name, worker).unwrap()
    }

    pub fn probe(manager: &WorkerManager, remote_url: &str) -> Option<String> {
        manager
            .call::<host_client::Reman, _, _>(
                0,
                host_client::FindRepository {
                    host: "probe".into(),
                    remote_url: remote_url.to_owned().into(),
                },
            )
            .unwrap()
            .repository
    }

    pub fn check_history_options(manager: &WorkerManager) -> Option<String> {
        manager
            .call::<ecosystem_client::Reman, _, _>(
                0,
                ecosystem_client::CheckOptions {
                    ecosystem: "history".into(),
                    options: reman_schema::reman::Options {
                        text: "other = 1\n".to_owned(),
                    },
                },
            )
            .unwrap()
            .problem
    }
}

impl WorkerFixture {
    pub fn probe_requests(&self) -> Vec<ServerRequest> {
        self.server
            .request_log()
            .into_iter()
            .filter(|request| {
                request.path != format!("/{}", Catalog::FILE_NAME)
                    && request.path != "/reman-test-worker"
            })
            .collect()
    }

    pub fn read_releases(manager: &WorkerManager, tags: &[String]) -> anyhow::Result<Vec<bool>> {
        let mut releases = Vec::new();

        manager.call_stream::<host_client::Reman, _, _>(
            0,
            host_client::ReadReleases {
                host: ProbeHost::NAME.into(),
                repository: "probe".into(),
                tags: tags.to_vec().into(),
            },
            &mut |progress| {
                if let host_client::ReadReleasesProgress::Release { state } = progress {
                    releases.push(state.has_tag);
                }
            },
        )?;

        Ok(releases)
    }

    pub fn upload(manager: &WorkerManager, url: &str, path: &Path) -> anyhow::Result<()> {
        manager.call_stream::<host_client::Reman, _, _>(
            0,
            host_client::UploadAssets {
                host: ProbeHost::NAME.into(),
                repository: "probe".into(),
                tag: url.to_owned().into(),
                assets: vec![reman_schema::reman::Asset {
                    name: "asset".to_owned(),
                    path: path.to_string_lossy().into_owned(),
                }]
                .into(),
            },
            &mut |_| {},
        )
    }
}
