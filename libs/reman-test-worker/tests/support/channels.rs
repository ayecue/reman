use std::future::Future;
use std::sync::Arc;

use duplex_core::{
    Channel, ChannelOptions, NextMessage, Peer, PendingConnection, Responder, ResponseStream,
    StreamResponder, Transport,
};
use duplex_driver_stream::StreamDriver;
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

pub struct Connection {
    pub reman: Transport<StreamDriver>,
    pub worker: Transport<StreamDriver>,
}

/// Dropping it closes all protocol channels.
pub struct WorkerFake {
    pub worker: Channel<worker_provider::Worker, StreamDriver>,
    pub ecosystem: Channel<ecosystem_provider::Worker, StreamDriver>,
    pub package_manager: Channel<package_manager_provider::Worker, StreamDriver>,
    pub registry: Channel<registry_provider::Worker, StreamDriver>,
    pub vcs: Channel<vcs_provider::Worker, StreamDriver>,
    pub host: Channel<host_provider::Worker, StreamDriver>,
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
                reman: StreamDriver::create_named_transport("stdio", reman_reader, reman_writer),
                worker: StreamDriver::create_named_transport("stdio", worker_reader, worker_writer),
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

        let worker = WorkerFake {
            worker: self.serve(),
            ecosystem: self.serve(),
            package_manager: self.serve(),
            registry: self.serve(),
            vcs: self.serve(),
            host: self.serve(),
        };

        DescriptionFake {
            response: DescriptionFake::describe_every_protocol(),
        }
        .attach(&worker.worker);
        EcosystemFake.attach(&worker.ecosystem);
        PackageManagerFake.attach(&worker.package_manager);
        RegistryFake.attach(&worker.registry);
        VcsFake.attach(&worker.vcs);
        HostFake.attach(&worker.host);

        worker
    }

    pub fn open<P>(&self, open_value: &P::OpenPayload) -> Channel<P, StreamDriver>
    where
        P: Peer,
        P::OpenPayload: typecast_core::Encode<typecast_binary::Binary>,
        P::Protocol: duplex_core::ProtocolCodec<typecast_binary::Binary>,
    {
        Channel::open(&self.reman, ChannelOptions::default(), open_value).unwrap()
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

    fn serve<P>(&self) -> Channel<P, StreamDriver>
    where
        P: Peer<OpenPayload = ()>,
        P::Protocol: duplex_core::ProtocolCodec<typecast_binary::Binary>,
    {
        Channel::new(&self.worker, ChannelOptions::default())
    }
}

impl DescriptionFake {
    pub fn describe_every_protocol() -> worker_provider::DescribeResponse {
        let version = |name: &str| worker_provider::ProtocolVersion {
            name: name.to_owned(),
            major: 1,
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
                let transport = StreamDriver::create_named_transport("stdio", reader, writer);
                let channel = Channel::<worker_provider::Worker, _>::new(
                    &transport,
                    ChannelOptions::default(),
                );

                DescriptionFake { response }.attach(&channel);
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
