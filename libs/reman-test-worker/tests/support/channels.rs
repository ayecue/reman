use std::any::Any;
use std::future::Future;
use std::sync::Arc;

use duplex_channel::{ChannelOptions, NextMessage, Responder, ResponseStream, StreamResponder};
use duplex_client::{Client, ClientChannel, ClientCodec};
use duplex_client_driver_stream::ClientStream;
use duplex_core::{ClientSide, Peer, Protocol, ProviderSide};
use duplex_provider::{PendingConnection, Provider};
use duplex_provider_driver_stream::{ProviderStream, StreamDriver};
use duplex_transport::{Transport, TransportOptions};
use reman_protocol_provider::{
    ecosystem_provider, host_provider, package_manager_provider, registry_provider, vcs_provider,
    worker_provider,
};
use reman_schema::reman::{
    Checkout, EcosystemDescription, HostDescription, PackageManagerDescription,
    RegistryDescription, ReleaseState, VersionSource, Workspace,
};
use reman_worker_manager::InProcessWorker;
use tokio::task::LocalSet;
use typecast_binary::Binary;

pub struct Connection {
    pub reman: Transport<StreamDriver<ClientStream>>,
    pub worker: Transport<StreamDriver<ProviderStream>>,
}

/// Dropping it closes all protocol channels.
pub struct WorkerFake {
    _channels: [Box<dyn Any>; 6],
}

pub struct DescriptionFake {
    pub response: worker_provider::DescribeResponse,
}

pub struct EcosystemFake;

pub struct PackageManagerFake;

pub struct RegistryFake;

pub struct VcsFake;

pub struct HostFake;

impl Connection {
    pub const ROOT: &str = "/repository";
    const STREAM_CAPACITY_BYTES: usize = 1 << 16;

    /// `duplex` channels require a current-thread runtime and `LocalSet`.
    pub fn run<F: Future<Output = ()>>(test: impl FnOnce(Connection) -> F) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        LocalSet::new().block_on(&runtime, async {
            let (reman_stream, worker_stream) = tokio::io::duplex(Self::STREAM_CAPACITY_BYTES);
            let (reman_reader, reman_writer) = tokio::io::split(reman_stream);
            let (worker_reader, worker_writer) = tokio::io::split(worker_stream);
            let connection = Connection {
                reman: StreamDriver::prepare_with_name(
                    ClientStream,
                    "stdio",
                    reman_reader,
                    reman_writer,
                    TransportOptions::default(),
                )
                .start()
                .unwrap(),
                worker: StreamDriver::prepare_with_name(
                    ProviderStream,
                    "stdio",
                    worker_reader,
                    worker_writer,
                    TransportOptions::default(),
                )
                .start()
                .unwrap(),
            };

            test(connection).await;
        });
    }

    pub fn serve_every_protocol(&self) -> WorkerFake {
        use ecosystem_provider::WorkerRouter as _;
        use host_provider::WorkerRouter as _;
        use package_manager_provider::WorkerRouter as _;
        use registry_provider::WorkerRouter as _;
        use vcs_provider::WorkerRouter as _;
        use worker_provider::WorkerRouter as _;

        let mut worker = self.create_provider();
        let mut ecosystem = self.create_provider();
        let mut package_manager = self.create_provider();
        let mut registry = self.create_provider();
        let mut vcs = self.create_provider();
        let mut host = self.create_provider();

        DescriptionFake {
            response: DescriptionFake::describe_every_protocol(),
        }
        .attach(&mut worker);
        EcosystemFake.attach(&mut ecosystem);
        PackageManagerFake.attach(&mut package_manager);
        RegistryFake.attach(&mut registry);
        VcsFake.attach(&mut vcs);
        HostFake.attach(&mut host);

        WorkerFake {
            _channels: [
                Box::new(worker.listen().unwrap()),
                Box::new(ecosystem.listen().unwrap()),
                Box::new(package_manager.listen().unwrap()),
                Box::new(registry.listen().unwrap()),
                Box::new(vcs.listen().unwrap()),
                Box::new(host.listen().unwrap()),
            ],
        }
    }

    pub fn open<P>(
        &self,
        open_value: &<P::Protocol as Protocol>::Open,
    ) -> ClientChannel<P, StreamDriver<ClientStream>>
    where
        P: Peer<Side = ClientSide, Protocol: ClientCodec<Binary>>,
    {
        Client::new(&self.reman, ChannelOptions::default())
            .open(open_value)
            .unwrap()
    }

    pub fn respond_with_items<I: 'static, F: 'static>(
        responder: StreamResponder<(), (), I, F>,
        items: Vec<I>,
    ) {
        tokio::task::spawn_local(async move {
            let mut writer = responder.start_items();

            writer.send_all(items).await.unwrap();
            writer.finish();
        });
    }

    pub async fn collect<I, F: std::fmt::Debug>(
        mut stream: ResponseStream<(), (), I, F>,
    ) -> Vec<I> {
        let mut items = Vec::new();

        while let Some(item) = stream.next().await {
            items.push(item.unwrap());
        }

        stream.end().await.unwrap();

        items
    }

    fn create_provider<P: Peer<Side = ProviderSide>>(
        &self,
    ) -> Provider<P, StreamDriver<ProviderStream>> {
        Provider::new(&self.worker, ChannelOptions::default())
    }
}

impl DescriptionFake {
    pub fn describe_every_protocol() -> worker_provider::DescribeResponse {
        let version = |name: &str| worker_provider::ProtocolVersion {
            name: name.to_owned(),
            major: 2,
            minor: 0,
        };

        worker_provider::DescribeResponse {
            protocols: [
                "reman-ecosystem",
                "reman-package-manager",
                "reman-registry",
                "reman-vcs",
                "reman-host",
            ]
            .map(version)
            .into(),
            ecosystems: EcosystemFake::describe(),
            package_managers: PackageManagerFake::describe(),
            registries: RegistryFake::describe(),
            version_controls: vec!["git".to_owned()],
            hosts: HostFake::describe(),
        }
    }

    /// `None` drains input without serving a protocol.
    pub fn serve_alone(response: Option<worker_provider::DescribeResponse>) -> InProcessWorker {
        Arc::new(move |mut reader, writer| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let response = response.clone();

            LocalSet::new().block_on(&runtime, async move {
                use worker_provider::WorkerRouter as _;

                let Some(response) = response else {
                    tokio::io::copy(&mut reader, &mut tokio::io::sink())
                        .await
                        .unwrap();

                    return;
                };
                let transport = StreamDriver::prepare_with_name(
                    ProviderStream,
                    "stdio",
                    reader,
                    writer,
                    TransportOptions::default(),
                );
                let mut provider = Provider::<worker_provider::Worker, _>::new(
                    transport.transport(),
                    ChannelOptions::default(),
                );

                DescriptionFake { response }.attach(&mut provider);

                let channel = provider.listen().unwrap();
                let _transport = transport.start().unwrap();

                channel.close_event().await;
            })
        })
    }
}

impl worker_provider::WorkerRouter for DescriptionFake {
    fn handle_describe(
        &self,
        _message: worker_provider::Describe,
        responder: Responder<worker_provider::DescribeResponse, worker_provider::Failure>,
        _next: NextMessage<worker_provider::Describe>,
    ) {
        responder.respond(self.response.clone());
    }
}

impl EcosystemFake {
    pub fn describe() -> Vec<EcosystemDescription> {
        vec![EcosystemDescription {
            name: "rust".to_owned(),
            prefix: "rs".to_owned(),
            version_source: VersionSource::Manifest,
            discovery: false,
            task_defaults: String::new(),
        }]
    }
}

impl ecosystem_provider::WorkerRouter for EcosystemFake {
    fn handle_connect(
        &self,
        session: ecosystem_provider::Session,
        connection: PendingConnection<ecosystem_provider::RemanEcosystem>,
    ) {
        assert_eq!(session.root, Connection::ROOT);
        connection.accept(());
    }

    fn handle_check_options(
        &self,
        message: ecosystem_provider::CheckOptions<'static>,
        responder: Responder<ecosystem_provider::CheckOptionsResponse, ecosystem_provider::Failure>,
        _next: NextMessage<ecosystem_provider::CheckOptions<'static>>,
    ) {
        if message.ecosystem != "rust" {
            return responder.fail(ecosystem_provider::Failure::Unknown {
                name: message.ecosystem.into_owned(),
            });
        }

        responder.respond(ecosystem_provider::CheckOptionsResponse {
            problem: Some(format!("unknown options: {}", message.options.text)),
        });
    }
}

impl PackageManagerFake {
    pub fn describe() -> Vec<PackageManagerDescription> {
        vec![PackageManagerDescription {
            name: "cargo".to_owned(),
            ecosystem: "rust".to_owned(),
            build_folders: vec!["target".to_owned()],
            lock_files: true,
            registry: Some("crates.io".to_owned()),
            task_defaults: String::new(),
        }]
    }
}

impl package_manager_provider::WorkerRouter for PackageManagerFake {
    fn handle_connect(
        &self,
        _session: package_manager_provider::Session,
        connection: PendingConnection<package_manager_provider::RemanPackageManager>,
    ) {
        connection.accept(());
    }

    fn handle_read_packages(
        &self,
        message: package_manager_provider::ReadPackages<'static>,
        responder: StreamResponder<
            (),
            (),
            package_manager_provider::WorkspacePackages,
            package_manager_provider::Failure,
        >,
        _next: NextMessage<package_manager_provider::ReadPackages<'static>>,
    ) {
        Connection::respond_with_items(
            responder,
            message
                .workspaces
                .iter()
                .map(|path| package_manager_provider::WorkspacePackages {
                    workspace: Workspace {
                        path: path.clone(),
                        packages: Vec::new(),
                    },
                })
                .collect(),
        );
    }
}

impl RegistryFake {
    pub fn describe() -> Vec<RegistryDescription> {
        vec![RegistryDescription {
            name: "crates.io".to_owned(),
            token_variables: vec!["CARGO_REGISTRY_TOKEN".to_owned()],
            token_origins: vec!["https://crates.io".to_owned()],
            authorization: "{token}".to_owned(),
            identity_variables: Vec::new(),
        }]
    }
}

impl registry_provider::WorkerRouter for RegistryFake {
    fn handle_connect(
        &self,
        _session: registry_provider::Session,
        connection: PendingConnection<registry_provider::RemanRegistry>,
    ) {
        connection.accept(());
    }

    fn handle_look_up_versions(
        &self,
        message: registry_provider::LookUpVersions<'static>,
        responder: StreamResponder<
            (),
            (),
            registry_provider::LookUpProgress,
            registry_provider::Failure,
        >,
        _next: NextMessage<registry_provider::LookUpVersions<'static>>,
    ) {
        Connection::respond_with_items(
            responder,
            message
                .packages
                .iter()
                .map(|package| registry_provider::LookUpProgress::Presence {
                    present: package.version == "1.0.0",
                })
                .collect(),
        );
    }
}

impl vcs_provider::WorkerRouter for VcsFake {
    fn handle_connect(
        &self,
        _session: vcs_provider::Session,
        connection: PendingConnection<vcs_provider::RemanVcs>,
    ) {
        connection.accept(());
    }

    fn handle_read_checkout(
        &self,
        _message: vcs_provider::ReadCheckout<'static>,
        responder: Responder<vcs_provider::ReadCheckoutResponse, vcs_provider::Failure>,
        _next: NextMessage<vcs_provider::ReadCheckout<'static>>,
    ) {
        responder.respond(vcs_provider::ReadCheckoutResponse {
            checkout: Checkout {
                workdir: Connection::ROOT.to_owned(),
                head: Some("0123456789".to_owned()),
                status: vec!["reman.toml".to_owned()],
                remote_url: None,
            },
        });
    }
}

impl HostFake {
    pub fn describe() -> Vec<HostDescription> {
        vec![HostDescription {
            name: "github".to_owned(),
            token_variables: vec!["GITHUB_TOKEN".to_owned()],
            token_origins: vec!["https://api.github.com".to_owned()],
            authorization: "Bearer {token}".to_owned(),
        }]
    }
}

impl host_provider::WorkerRouter for HostFake {
    fn handle_read_releases(
        &self,
        message: host_provider::ReadReleases<'static>,
        responder: StreamResponder<
            (),
            (),
            host_provider::ReadReleasesProgress,
            host_provider::Failure,
        >,
        _next: NextMessage<host_provider::ReadReleases<'static>>,
    ) {
        Connection::respond_with_items(
            responder,
            message
                .tags
                .iter()
                .map(|tag| host_provider::ReadReleasesProgress::Release {
                    state: ReleaseState {
                        has_tag: true,
                        has_release: false,
                        assets: vec![format!("{tag}.tar.gz")],
                    },
                })
                .collect(),
        );
    }
}
