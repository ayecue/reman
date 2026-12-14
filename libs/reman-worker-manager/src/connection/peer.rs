use std::cell::OnceCell;
use std::fmt::Debug;

use duplex_core::{Channel, ChannelOptions, Peer, ProtocolCodec, Transport};
use duplex_driver_stream::StreamDriver;
use reman_protocol_client::{
    ecosystem_client, host_client, package_manager_client, registry_client, vcs_client,
};
use typecast_binary::Binary;

use super::super::credential::{CredentialScope, RequestRouter};
use super::super::kind::WorkerKind;
use super::channel_set::ChannelSet;
use super::response::WorkerFailure;

pub trait KindPeer: Peer<Protocol: ProtocolCodec<Binary>> + Sized + 'static {
    const KIND: WorkerKind;
    type Failure: Debug + Send + 'static;

    fn find_channel(channels: &ChannelSet) -> &OnceCell<Channel<Self, StreamDriver>>;

    fn open(
        transport: &Transport<StreamDriver>,
        root: &str,
    ) -> Result<Channel<Self, StreamDriver>, duplex_core::Error>;

    fn convert_failure(failure: Self::Failure) -> WorkerFailure;

    fn attach_router(_channel: &Channel<Self, StreamDriver>, _scope: CredentialScope) {}
}

macro_rules! kind_peer {
    ($protocol:ident, $kind:ident, $field:ident, $root:ident => $session:expr $(, $router:path)?) => {
        impl KindPeer for $protocol::Reman {
            type Failure = $protocol::Failure;

            const KIND: WorkerKind = WorkerKind::$kind;

            fn find_channel(channels: &ChannelSet) -> &OnceCell<Channel<Self, StreamDriver>> {
                &channels.$field
            }

            fn open(
                transport: &Transport<StreamDriver>,
                $root: &str,
            ) -> Result<Channel<Self, StreamDriver>, duplex_core::Error> {
                Channel::open(transport, ChannelOptions::default(), &$session)
            }

            fn convert_failure(failure: Self::Failure) -> WorkerFailure {
                match failure {
                    $protocol::Failure::Error { message } => WorkerFailure::Error(message),
                    $protocol::Failure::Unknown { name } => WorkerFailure::Unknown(name),
                }
            }

            $(
                fn attach_router(channel: &Channel<Self, StreamDriver>, scope: CredentialScope) {
                    <RequestRouter as $router>::attach(RequestRouter::new(scope), channel);
                }
            )?
        }
    };
}

kind_peer!(ecosystem_client, Ecosystem, ecosystem, root => ecosystem_client::Session {
    root: root.to_owned(),
});

kind_peer!(package_manager_client, PackageManager, package_manager, root => package_manager_client::Session {
    root: root.to_owned(),
});

kind_peer!(registry_client, Registry, registry, root => registry_client::Session {
    root: root.to_owned(),
}, registry_client::RemanRouter);

kind_peer!(vcs_client, VersionControl, vcs, root => vcs_client::Session {
    folder: root.to_owned(),
});

kind_peer!(host_client, Host, host, _root => (), host_client::RemanRouter);
