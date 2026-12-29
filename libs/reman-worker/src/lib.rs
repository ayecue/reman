#[cfg(any(feature = "registry", feature = "host"))]
mod client;
mod service;

use std::any::Any;
use std::process::ExitCode;
#[cfg(any(
    feature = "ecosystem",
    feature = "package-manager",
    feature = "registry",
    feature = "vcs",
    feature = "host"
))]
use std::sync::Arc;

use anyhow::Result;
#[cfg(any(feature = "registry", feature = "host"))]
use client::RemanClient;
use duplex_channel::ChannelOptions;
#[cfg(any(
    feature = "ecosystem",
    feature = "package-manager",
    feature = "registry",
    feature = "vcs",
    feature = "host"
))]
use duplex_core::{Peer, Protocol};
use duplex_provider::Provider;
use duplex_provider_driver_stream::StreamDriver;
pub use duplex_provider_driver_worker::process::PanicPolicy;
use duplex_provider_driver_worker::process::{self, ProviderProcess};
use duplex_transport::Transport;
#[cfg(feature = "ecosystem")]
use reman_es_core::Ecosystem;
#[cfg(feature = "host")]
use reman_host_core::Host;
#[cfg(feature = "package-manager")]
use reman_pm_core::PackageManager;
#[cfg(feature = "registry")]
use reman_pm_core::Registry;
#[cfg(feature = "ecosystem")]
use reman_protocol_provider::ecosystem_provider;
#[cfg(feature = "host")]
use reman_protocol_provider::host_provider;
#[cfg(feature = "package-manager")]
use reman_protocol_provider::package_manager_provider;
#[cfg(feature = "registry")]
use reman_protocol_provider::registry_provider;
#[cfg(feature = "vcs")]
use reman_protocol_provider::vcs_provider;
#[cfg(any(
    feature = "ecosystem",
    feature = "package-manager",
    feature = "registry",
    feature = "vcs",
    feature = "host"
))]
use reman_protocol_provider::worker_provider::ProtocolVersion;
use reman_protocol_provider::worker_provider::{self, DescribeResponse};
#[cfg(feature = "vcs")]
use reman_vcs_core::VersionControl;
use service::description::DescriptionService;
#[cfg(feature = "ecosystem")]
use service::ecosystem::EcosystemService;
#[cfg(feature = "host")]
use service::host::HostService;
#[cfg(feature = "package-manager")]
use service::package_manager::PackageManagerService;
#[cfg(feature = "registry")]
use service::registry::RegistryService;
#[cfg(feature = "vcs")]
use service::vcs::VcsService;
use tokio::io::{AsyncRead, AsyncWrite};

type WorkerDriver = StreamDriver<ProviderProcess>;

#[derive(Clone, Default)]
pub struct Worker {
    panic_policy: PanicPolicy,
    #[cfg(feature = "ecosystem")]
    ecosystems: Vec<Arc<dyn Ecosystem>>,
    #[cfg(feature = "package-manager")]
    package_managers: Vec<Arc<dyn PackageManager>>,
    #[cfg(feature = "registry")]
    registries: Vec<Arc<dyn Registry>>,
    #[cfg(feature = "vcs")]
    version_controls: Vec<Arc<dyn VersionControl>>,
    #[cfg(feature = "host")]
    hosts: Vec<Arc<dyn Host>>,
}

impl Worker {
    pub fn new() -> Self {
        Self::default()
    }

    /// `PanicPolicy::Exit(101)` by default.
    pub fn panic_policy(mut self, panic_policy: PanicPolicy) -> Self {
        self.panic_policy = panic_policy;

        self
    }

    #[cfg(feature = "ecosystem")]
    pub fn ecosystem(mut self, ecosystem: impl Ecosystem + 'static) -> Self {
        self.ecosystems.push(Arc::new(ecosystem));

        self
    }

    #[cfg(feature = "package-manager")]
    pub fn package_manager(mut self, manager: impl PackageManager + 'static) -> Self {
        self.package_managers.push(Arc::new(manager));

        self
    }

    #[cfg(feature = "registry")]
    pub fn registry(mut self, registry: impl Registry + 'static) -> Self {
        self.registries.push(Arc::new(registry));

        self
    }

    #[cfg(feature = "vcs")]
    pub fn version_control(mut self, version_control: impl VersionControl + 'static) -> Self {
        self.version_controls.push(Arc::new(version_control));

        self
    }

    #[cfg(feature = "host")]
    pub fn host(mut self, host: impl Host + 'static) -> Self {
        self.hosts.push(Arc::new(host));

        self
    }

    /// Standard input and output are reserved for protocol messages.
    pub fn serve(self) -> ExitCode {
        process::Worker::new()
            .set_panic_policy(self.panic_policy)
            .serve(ProviderProcess, |transport| self.serve_transport(transport))
    }

    pub fn serve_stream(
        self,
        reader: impl AsyncRead + Unpin + 'static,
        writer: impl AsyncWrite + Unpin + 'static,
    ) -> ExitCode {
        process::Worker::new()
            .set_panic_policy(self.panic_policy)
            .serve_stream(ProviderProcess, reader, writer, |transport| {
                self.serve_transport(transport)
            })
    }

    #[cfg(any(
        feature = "ecosystem",
        feature = "package-manager",
        feature = "registry",
        feature = "vcs",
        feature = "host"
    ))]
    fn describe_protocol<P: Peer>(is_served: bool) -> Option<ProtocolVersion> {
        let version = <P::Protocol as Protocol>::VERSION;

        is_served.then(|| ProtocolVersion {
            name: <P::Protocol as Protocol>::CHANNEL.to_owned(),
            major: version.major,
            minor: version.minor,
        })
    }

    fn serve_transport(
        self,
        transport: &Transport<WorkerDriver>,
    ) -> Result<impl Future<Output = Result<()>> + use<>> {
        #[cfg(feature = "ecosystem")]
        let (mut ecosystem, ecosystems) = (
            Provider::<ecosystem_provider::Worker, _>::new(transport, ChannelOptions::default()),
            EcosystemService::new(self.ecosystems)?,
        );
        #[cfg(feature = "package-manager")]
        let (mut package_manager, package_managers) = (
            Provider::<package_manager_provider::Worker, _>::new(
                transport,
                ChannelOptions::default(),
            ),
            PackageManagerService::new(self.package_managers)?,
        );
        #[cfg(feature = "registry")]
        let mut registry =
            Provider::<registry_provider::Worker, _>::new(transport, ChannelOptions::default());
        #[cfg(feature = "registry")]
        let registries =
            RegistryService::new(self.registries, RemanClient::new(registry.weak_channel()))?;
        #[cfg(feature = "vcs")]
        let (mut vcs, version_controls) = (
            Provider::<vcs_provider::Worker, _>::new(transport, ChannelOptions::default()),
            VcsService::new(self.version_controls)?,
        );
        #[cfg(feature = "host")]
        let mut host =
            Provider::<host_provider::Worker, _>::new(transport, ChannelOptions::default());
        #[cfg(feature = "host")]
        let hosts = HostService::new(self.hosts, RemanClient::new(host.weak_channel()))?;

        let response = DescribeResponse {
            protocols: Vec::new(),
            #[cfg(feature = "ecosystem")]
            ecosystems: ecosystems.describe(),
            #[cfg(not(feature = "ecosystem"))]
            ecosystems: Vec::new(),
            #[cfg(feature = "package-manager")]
            package_managers: package_managers.describe(),
            #[cfg(not(feature = "package-manager"))]
            package_managers: Vec::new(),
            #[cfg(feature = "registry")]
            registries: registries.describe(),
            #[cfg(not(feature = "registry"))]
            registries: Vec::new(),
            #[cfg(feature = "vcs")]
            version_controls: version_controls.describe(),
            #[cfg(not(feature = "vcs"))]
            version_controls: Vec::new(),
            #[cfg(feature = "host")]
            hosts: hosts.describe(),
            #[cfg(not(feature = "host"))]
            hosts: Vec::new(),
        };
        let protocols: [Option<worker_provider::ProtocolVersion>; _] = [
            #[cfg(feature = "ecosystem")]
            Self::describe_protocol::<ecosystem_provider::Worker>(!response.ecosystems.is_empty()),
            #[cfg(feature = "package-manager")]
            Self::describe_protocol::<package_manager_provider::Worker>(
                !response.package_managers.is_empty(),
            ),
            #[cfg(feature = "registry")]
            Self::describe_protocol::<registry_provider::Worker>(!response.registries.is_empty()),
            #[cfg(feature = "vcs")]
            Self::describe_protocol::<vcs_provider::Worker>(!response.version_controls.is_empty()),
            #[cfg(feature = "host")]
            Self::describe_protocol::<host_provider::Worker>(!response.hosts.is_empty()),
        ];
        let mut worker =
            Provider::<worker_provider::Worker, _>::new(transport, ChannelOptions::default());

        {
            use worker_provider::WorkerRouter as _;

            DescriptionService {
                response: DescribeResponse {
                    protocols: protocols.into_iter().flatten().collect(),
                    ..response
                },
            }
            .attach(&mut worker);
        }

        #[cfg(feature = "ecosystem")]
        {
            use ecosystem_provider::WorkerRouter as _;

            ecosystems.attach(&mut ecosystem);
        }

        #[cfg(feature = "package-manager")]
        {
            use package_manager_provider::WorkerRouter as _;

            package_managers.attach(&mut package_manager);
        }

        #[cfg(feature = "registry")]
        {
            use registry_provider::WorkerRouter as _;

            registries.attach(&mut registry);
        }

        #[cfg(feature = "vcs")]
        {
            use vcs_provider::WorkerRouter as _;

            version_controls.attach(&mut vcs);
        }

        #[cfg(feature = "host")]
        {
            use host_provider::WorkerRouter as _;

            hosts.attach(&mut host);
        }

        let channels: [Box<dyn Any>; _] = [
            Box::new(worker.listen()?),
            #[cfg(feature = "ecosystem")]
            Box::new(ecosystem.listen()?),
            #[cfg(feature = "package-manager")]
            Box::new(package_manager.listen()?),
            #[cfg(feature = "registry")]
            Box::new(registry.listen()?),
            #[cfg(feature = "vcs")]
            Box::new(vcs.listen()?),
            #[cfg(feature = "host")]
            Box::new(host.listen()?),
        ];

        Ok(async move {
            // Dropping a channel closes it. `Worker::serve` ends this future once the transport disconnects.
            let _channels = channels;

            std::future::pending().await
        })
    }
}
