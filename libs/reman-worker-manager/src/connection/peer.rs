use std::cell::OnceCell;
use std::fmt::Debug;

use duplex_client::{Client, ClientChannel, ClientCodec, ConnectError};
use duplex_core::{ClientSide, Peer};
use reman_protocol_client::{
    ecosystem_client, host_client, package_manager_client, registry_client, vcs_client,
};
use typecast_binary::Binary;

use super::super::credential::{CredentialScope, RequestRouter};
use super::super::kind::WorkerKind;
use super::WorkerDriver;
use super::channel_set::ChannelSet;
use super::response::WorkerFailure;

pub trait KindPeer:
    Peer<Side = ClientSide, Protocol: ClientCodec<Binary>> + Sized + 'static
{
    const KIND: WorkerKind;
    type Failure: Debug + Send + 'static;

    fn find_channel(channels: &ChannelSet) -> &OnceCell<ClientChannel<Self, WorkerDriver>>;

    fn open(
        client: Client<Self, WorkerDriver>,
        root: &str,
    ) -> Result<ClientChannel<Self, WorkerDriver>, ConnectError>;

    fn convert_failure(failure: Self::Failure) -> WorkerFailure;

    fn attach_router(_client: &mut Client<Self, WorkerDriver>, _scope: CredentialScope) {}
}

macro_rules! kind_peer {
    ($protocol:ident, $kind:ident, $field:ident, $root:ident => $session:expr $(, $router:path)?) => {
        impl KindPeer for $protocol::Reman {
            type Failure = $protocol::Failure;

            const KIND: WorkerKind = WorkerKind::$kind;

            fn find_channel(channels: &ChannelSet) -> &OnceCell<ClientChannel<Self, WorkerDriver>> {
                &channels.$field
            }

            fn open(
                client: Client<Self, WorkerDriver>,
                $root: &str,
            ) -> Result<ClientChannel<Self, WorkerDriver>, ConnectError> {
                client.open(&$session)
            }

            fn convert_failure(failure: Self::Failure) -> WorkerFailure {
                match failure {
                    $protocol::Failure::Error { message } => WorkerFailure::Error(message),
                    $protocol::Failure::Unknown { name } => WorkerFailure::Unknown(name),
                }
            }

            $(
                fn attach_router(client: &mut Client<Self, WorkerDriver>, scope: CredentialScope) {
                    <RequestRouter as $router>::attach(RequestRouter::new(scope), client);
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
