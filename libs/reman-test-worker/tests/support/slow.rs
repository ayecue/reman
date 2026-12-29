use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use duplex_channel::{ChannelOptions, NextMessage, Responder};
use duplex_provider::{PendingConnection, Provider};
use duplex_provider_driver_stream::{ProviderStream, StreamDriver};
use duplex_transport::TransportOptions;
use reman_es_core::{
    Ecosystem, FileEditor, FileTree, Package, PackageDiscovery, VersionChange, VersionScheme,
};
use reman_protocol_provider::{ecosystem_provider, worker_provider};
use reman_test_support::RepositoryFixture;
use reman_worker::Worker;
use reman_worker_manager::{CredentialSet, InProcessWorker, WorkerConnection, WorkerStart};
use tokio::task::LocalSet;

use super::channels::DescriptionFake;

/// Package reads take `PAUSE`; option key `hang` blocks until the test ends.
pub struct SlowFake {
    gate: Arc<Mutex<Receiver<()>>>,
}

/// Blocks the channel thread for `SlowFake::PAUSE`, preventing ping responses.
pub struct StallFake;

/// Dropping the connection releases a blocked call.
pub struct SlowWorker {
    pub connection: WorkerConnection,
    _gate: Sender<()>,
}

impl SlowFake {
    pub const NAME: &str = "slow";
    /// Exceeds the health-check timeout without a ping response.
    pub const PAUSE: Duration = Duration::from_secs(25);
}

impl StallFake {
    pub fn start() -> WorkerConnection {
        let serve: InProcessWorker = Arc::new(|reader, writer| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();

            LocalSet::new().block_on(&runtime, async move {
                use ecosystem_provider::WorkerRouter as _;
                use worker_provider::WorkerRouter as _;

                let transport = StreamDriver::prepare_with_name(
                    ProviderStream,
                    "stdio",
                    reader,
                    writer,
                    TransportOptions::default(),
                );
                let mut description = Provider::<worker_provider::Worker, _>::new(
                    transport.transport(),
                    ChannelOptions::default(),
                );
                let mut ecosystem = Provider::<ecosystem_provider::Worker, _>::new(
                    transport.transport(),
                    ChannelOptions::default(),
                );

                DescriptionFake {
                    response: worker_provider::DescribeResponse {
                        protocols: vec![worker_provider::ProtocolVersion {
                            name: "reman-ecosystem".to_owned(),
                            major: 2,
                            minor: 0,
                        }],
                        ecosystems: Vec::new(),
                        package_managers: Vec::new(),
                        registries: Vec::new(),
                        version_controls: Vec::new(),
                        hosts: Vec::new(),
                    },
                }
                .attach(&mut description);
                StallFake.attach(&mut ecosystem);

                let _description = description.listen().unwrap();
                let ecosystem = ecosystem.listen().unwrap();
                let _transport = transport.start().unwrap();

                ecosystem.close_event().await;
            });
        });

        WorkerConnection::start(
            "stall",
            &WorkerStart::InProcess(serve),
            Path::new("/"),
            0,
            &CredentialSet::default(),
        )
        .unwrap()
    }
}

impl ecosystem_provider::WorkerRouter for StallFake {
    fn handle_connect(
        &self,
        _session: ecosystem_provider::Session,
        connection: PendingConnection<ecosystem_provider::RemanEcosystem>,
    ) {
        connection.accept(());
    }

    fn handle_check_options(
        &self,
        _message: ecosystem_provider::CheckOptions<'static>,
        responder: Responder<ecosystem_provider::CheckOptionsResponse, ecosystem_provider::Failure>,
        _next: NextMessage<ecosystem_provider::CheckOptions<'static>>,
    ) {
        std::thread::sleep(SlowFake::PAUSE);
        responder.respond(ecosystem_provider::CheckOptionsResponse { problem: None });
    }
}

impl SlowWorker {
    pub fn start() -> Self {
        let (gate, receiver) = std::sync::mpsc::channel();
        let fake = SlowFake {
            gate: Arc::new(Mutex::new(receiver)),
        };
        let start = WorkerStart::InProcess(RepositoryFixture::serve_in_process(
            Worker::new().ecosystem(fake),
        ));
        let connection =
            WorkerConnection::start("slow", &start, Path::new("/"), 0, &CredentialSet::default())
                .unwrap();

        SlowWorker {
            connection,
            _gate: gate,
        }
    }
}

impl Ecosystem for SlowFake {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn prefix(&self) -> &str {
        "sl"
    }

    fn version_scheme(&self) -> &dyn VersionScheme {
        self
    }

    fn discovery(&self) -> Option<&dyn PackageDiscovery> {
        Some(self)
    }

    fn check_options(&self, options: &toml::Table) -> Result<()> {
        if options.contains_key("hang") {
            let _ = self.gate.lock().unwrap().recv();
        }

        Ok(())
    }
}

impl PackageDiscovery for SlowFake {
    fn find_workspaces(&self, _tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        Ok(files.to_vec())
    }

    fn packages(&self, _tree: &FileTree<'_>, _workspace: &Path) -> Result<Vec<Package>> {
        std::thread::sleep(Self::PAUSE);

        Ok(Vec::new())
    }
}

impl VersionScheme for SlowFake {
    fn write_versions(
        &self,
        _changes: &[VersionChange<'_>],
        _edits: &mut dyn FileEditor,
    ) -> Result<()> {
        Ok(())
    }
}
