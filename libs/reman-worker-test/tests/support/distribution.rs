use std::path::Path;

use indexmap::IndexMap;
use reman_core::config::{File, PluginTable};
use reman_test_support::FileServer;
use reman_worker_client::{PluginBinary, PluginCache, PluginManifest, PluginStore, WorkerLoader};
use tempfile::TempDir;

use super::WorkerFixture;

pub struct DistributionFixture {
    pub worker: WorkerFixture,
    pub server: FileServer,
    pub cache: TempDir,
    pub binary: Vec<u8>,
}

impl DistributionFixture {
    pub const BINARY: &str = "reman-test-worker";

    pub fn new() -> Self {
        let server = FileServer::new();
        let worker = WorkerFixture::with_plugin_text(&format!(
            "[plugins.test]\nsource = {:?}\necosystems = [\"rust\", \"history\"]\npackage-managers = [\"cargo\"]\n",
            server.url(PluginManifest::FILE_NAME)
        ));
        let binary = std::fs::read(WorkerFixture::WORKER).unwrap();
        let fixture = DistributionFixture {
            worker,
            server,
            cache: tempfile::tempdir().unwrap(),
            binary,
        };

        fixture.release("0.1.0", &[PluginStore::host_target().as_str()]);

        fixture
    }

    pub fn release(&self, version: &str, targets: &[&str]) {
        let path = format!("v{version}/{}", Self::BINARY);
        let binaries = targets
            .iter()
            .map(|target| {
                (
                    (*target).to_owned(),
                    PluginBinary {
                        url: self.server.url(&path),
                        sha256: PluginStore::hash(&self.binary),
                    },
                )
            })
            .collect();
        let manifest = PluginManifest {
            format: PluginManifest::FORMAT,
            name: "test".to_owned(),
            version: version.to_owned(),
            ecosystems: vec!["rust".to_owned(), "history".to_owned()],
            package_managers: vec!["cargo".to_owned()],
            binaries,
        };

        self.server.serve(&path, &self.binary);
        self.server.serve(
            PluginManifest::FILE_NAME,
            manifest.render().unwrap().as_bytes(),
        );
    }

    pub fn root(&self) -> &Path {
        self.worker.fixture.root()
    }

    pub fn store(&self) -> PluginStore {
        PluginStore::new(PluginCache::new(self.cache.path().to_owned()))
    }

    pub fn plugins(&self) -> IndexMap<String, PluginTable> {
        File::read(&self.root().join("reman.toml")).unwrap().plugins
    }

    pub fn update(&self) -> Vec<String> {
        let (edits, report) = self
            .store()
            .update(self.root(), &self.plugins(), &[])
            .unwrap();

        edits.apply().unwrap();

        report
    }

    pub fn install(&self) -> anyhow::Result<Vec<String>> {
        self.store().install(self.root(), &self.plugins())
    }

    pub fn loader(&self) -> WorkerLoader {
        WorkerLoader::with_store(self.store())
    }

    pub fn reman(&self) -> reman_core::Reman {
        reman_core::Reman::builder()
            .version_control(self.worker.fixture.vcs.clone())
            .host(self.worker.fixture.host.clone())
            .plugin_loader(self.loader())
            .build()
            .unwrap()
    }

    pub fn collect_files(folder: &Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();

        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            if entry.path().is_dir() {
                files.extend(Self::collect_files(&entry.path()));
            } else {
                files.push(entry.path());
            }
        }

        files
    }

    pub fn load_error(&self) -> String {
        format!("{:#}", self.reman().load(self.root()).err().unwrap())
    }
}
