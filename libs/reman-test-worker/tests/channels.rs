use std::path::Path;

use reman_protocol_client::{
    ecosystem_client, host_client, package_manager_client, registry_client, vcs_client,
    worker_client,
};
use reman_protocol_provider::worker_provider;
use reman_schema::reman::{Checkout, Options, RegistryPackage, ReleaseState, Workspace};
use reman_worker_manager::{CredentialSet, WorkerConnection, WorkerKind, WorkerStart};

use crate::support::channels::{
    Connection, DescriptionFake, EcosystemFake, HostFake, PackageManagerFake, RegistryFake,
};

#[test]
fn should_serve_every_protocol_on_one_connection() {
    Connection::run(|connection| async move {
        let _worker = connection.serve_every_protocol();

        let ecosystem = connection.open::<ecosystem_client::Reman>(&ecosystem_client::Session {
            root: Connection::ROOT.to_owned(),
        });
        let package_manager =
            connection.open::<package_manager_client::Reman>(&package_manager_client::Session {
                root: Connection::ROOT.to_owned(),
            });
        let registry = connection.open::<registry_client::Reman>(&registry_client::Session {
            root: Connection::ROOT.to_owned(),
        });
        let vcs = connection.open::<vcs_client::Reman>(&vcs_client::Session {
            folder: Connection::ROOT.to_owned(),
        });
        let host = connection.open::<host_client::Reman>(&());

        let check = ecosystem
            .send(&ecosystem_client::CheckOptions {
                ecosystem: "rust".into(),
                options: Options {
                    text: "lock = true".to_owned(),
                },
            })
            .unwrap()
            .await
            .unwrap();
        let packages = Connection::collect(
            package_manager
                .send(&package_manager_client::ReadPackages {
                    package_manager: "cargo".into(),
                    build_folders: vec!["target".to_owned()].into(),
                    workspaces: vec!["rs".to_owned()].into(),
                })
                .unwrap(),
        )
        .await;
        let lookup = Connection::collect(
            registry
                .send(&registry_client::LookUpVersions {
                    registry: "crates.io".into(),
                    packages: vec![
                        RegistryPackage {
                            name: "reman-core".to_owned(),
                            version: "1.0.0".to_owned(),
                        },
                        RegistryPackage {
                            name: "reman-core".to_owned(),
                            version: "1.1.0".to_owned(),
                        },
                    ]
                    .into(),
                })
                .unwrap(),
        )
        .await;
        let checkout = vcs
            .send(&vcs_client::ReadCheckout {
                version_control: "git".into(),
            })
            .unwrap()
            .await
            .unwrap();
        let releases = Connection::collect(
            host.send(&host_client::ReadReleases {
                host: "github".into(),
                repository: "ayecue/reman".into(),
                tags: vec!["reman-cli/v1.0.0".to_owned()].into(),
            })
            .unwrap(),
        )
        .await;

        assert_eq!(
            check.problem.as_deref(),
            Some("unknown options: lock = true")
        );
        assert_eq!(
            packages,
            [package_manager_client::WorkspacePackages {
                workspace: Workspace {
                    path: "rs".to_owned(),
                    packages: Vec::new(),
                },
            }]
        );
        assert_eq!(
            lookup,
            [
                registry_client::LookUpProgress::Presence { present: true },
                registry_client::LookUpProgress::Presence { present: false }
            ]
        );
        assert_eq!(
            checkout.checkout,
            Checkout {
                workdir: Connection::ROOT.to_owned(),
                head: Some("0123456789".to_owned()),
                status: vec!["reman.toml".to_owned()],
                remote_url: None,
            }
        );
        assert_eq!(
            releases,
            [host_client::ReadReleasesProgress::Release {
                state: ReleaseState {
                    has_tag: true,
                    has_release: false,
                    assets: vec!["reman-cli/v1.0.0.tar.gz".to_owned()],
                },
            }]
        );
    });
}

#[test]
fn should_describe_what_the_worker_serves_on_reman_worker() {
    Connection::run(|connection| async move {
        let _worker = connection.serve_every_protocol();

        let worker = connection.open::<worker_client::Reman>(&());
        let description = worker
            .send(&worker_client::Describe {})
            .unwrap()
            .await
            .unwrap();

        assert_eq!(
            description
                .protocols
                .iter()
                .map(|protocol| format!("{} {}.{}", protocol.name, protocol.major, protocol.minor))
                .collect::<Vec<_>>(),
            [
                "reman-ecosystem 2.0",
                "reman-package-manager 2.0",
                "reman-registry 2.0",
                "reman-vcs 2.0",
                "reman-host 2.0"
            ]
        );
        assert_eq!(description.ecosystems, EcosystemFake::describe());
        assert_eq!(description.package_managers, PackageManagerFake::describe());
        assert_eq!(description.registries, RegistryFake::describe());
        assert_eq!(description.version_controls, ["git"]);
        assert_eq!(description.hosts, HostFake::describe());
    });
}

#[test]
fn should_stop_naming_the_worker_and_protocol_when_a_described_protocol_doesnt_open() {
    let start = WorkerStart::InProcess(DescriptionFake::serve_alone(Some(
        worker_provider::DescribeResponse {
            protocols: vec![worker_provider::ProtocolVersion {
                name: "reman-vcs".to_owned(),
                major: 2,
                minor: 0,
            }],
            ecosystems: Vec::new(),
            package_managers: Vec::new(),
            registries: Vec::new(),
            version_controls: vec!["git".to_owned()],
            hosts: Vec::new(),
        },
    )));
    let connection = WorkerConnection::start(
        "describer",
        &start,
        Path::new(Connection::ROOT),
        0,
        &CredentialSet::default(),
    )
    .unwrap();
    let error = connection
        .call::<vcs_client::Reman, _, _>(vcs_client::ReadCheckout {
            version_control: "git".into(),
        })
        .err()
        .unwrap();

    assert_eq!(
        connection.description().kinds(),
        [WorkerKind::VersionControl]
    );
    assert!(
        format!("{error:#}").starts_with(
            "the worker describer (in this process) gave no response to ReadCheckout: it describes the \
             protocol reman-vcs, but didn't accept its channel within 10 s"
        ),
        "{error:#}"
    );
}

#[test]
fn should_refuse_a_call_on_a_protocol_the_worker_doesnt_describe() {
    let start = WorkerStart::InProcess(DescriptionFake::serve_alone(Some(
        worker_provider::DescribeResponse {
            protocols: Vec::new(),
            ecosystems: Vec::new(),
            package_managers: Vec::new(),
            registries: Vec::new(),
            version_controls: Vec::new(),
            hosts: Vec::new(),
        },
    )));
    let connection = WorkerConnection::start(
        "describer",
        &start,
        Path::new(Connection::ROOT),
        0,
        &CredentialSet::default(),
    )
    .unwrap();
    let error = connection
        .call::<vcs_client::Reman, _, _>(vcs_client::ReadCheckout {
            version_control: "git".into(),
        })
        .err()
        .unwrap();

    assert!(
        format!("{error:#}").starts_with(
            "the worker describer (in this process) gave no response to ReadCheckout: it doesn't describe \
             the protocol reman-vcs"
        ),
        "{error:#}"
    );
}

#[test]
fn should_refuse_a_worker_that_names_a_kind_without_its_protocol() {
    let start = WorkerStart::InProcess(DescriptionFake::serve_alone(Some(
        worker_provider::DescribeResponse {
            protocols: Vec::new(),
            ecosystems: Vec::new(),
            package_managers: Vec::new(),
            registries: Vec::new(),
            version_controls: vec!["git".to_owned()],
            hosts: Vec::new(),
        },
    )));
    let error = WorkerConnection::start(
        "describer",
        &start,
        Path::new(Connection::ROOT),
        0,
        &CredentialSet::default(),
    )
    .err()
    .unwrap();

    assert_eq!(
        format!("{error:#}"),
        "the description of the worker describer (in this process): it names version control git, but doesn't \
         describe the protocol reman-vcs"
    );
}

#[test]
fn should_stop_naming_a_worker_that_serves_no_reman_worker() {
    let start = WorkerStart::InProcess(DescriptionFake::serve_alone(None));
    let error = WorkerConnection::start(
        "silent",
        &start,
        Path::new(Connection::ROOT),
        0,
        &CredentialSet::default(),
    )
    .err()
    .unwrap();

    assert!(
        format!("{error:#}").starts_with(
            "the worker silent (in this process) gave no response to the description on reman-worker: didn't \
             accept its channel within 10 s; a reman 2.0 worker serves it"
        ),
        "{error:#}"
    );
}

#[test]
fn should_fail_a_call_that_names_what_the_worker_doesnt_serve() {
    Connection::run(|connection| async move {
        let _worker = connection.serve_every_protocol();

        let ecosystem = connection.open::<ecosystem_client::Reman>(&ecosystem_client::Session {
            root: Connection::ROOT.to_owned(),
        });
        let response = ecosystem
            .send(&ecosystem_client::CheckOptions {
                ecosystem: "go".into(),
                options: Options {
                    text: String::new(),
                },
            })
            .unwrap()
            .await;

        match response {
            Err(duplex_transport::Error::Failure(ecosystem_client::Failure::Unknown { name })) => {
                assert_eq!(name, "go");
            }
            other => panic!("expected the failure `Unknown`, got {other:?}"),
        }
    });
}
