use std::path::Path;

use duplex_channel::ChannelOptions;
use duplex_client::Client;
use duplex_client_driver_stream::StreamDriver;
use duplex_client_driver_worker::process::{ClientProcess, Command, Process};
use reman_protocol_client::package_manager_client;
use reman_schema::reman::{Package, PublishPackage, PublishPlan};

pub struct PublishWorker {
    pub identity: Option<&'static str>,
}

impl PublishWorker {
    const IDENTITY_VARIABLE: &str = "ACTIONS_ID_TOKEN_REQUEST_URL";
    const OUTPUT: &str = "/tmp/out";

    pub fn request_plan(&self, uses_token: bool, uses_identity: bool) -> Vec<String> {
        use package_manager_client as client;

        self.run_worker(move |process, root| async move {
            let channel =
                Client::<client::Reman, _>::new(process.transport(), ChannelOptions::default())
                    .open(&client::Session { root })
                    .unwrap();

            channel
                .send(&client::CreatePublishPlan {
                    package_manager: "npm".into(),
                    registry: "npm".into(),
                    workspace: "".into(),
                    packages: vec![Self::create_package()].into(),
                    output: Self::OUTPUT.into(),
                    uses_token,
                    uses_identity,
                })
                .unwrap()
                .await
                .unwrap()
                .plan
        })
    }

    fn run_worker<F: Future<Output = PublishPlan>>(
        &self,
        send: impl FnOnce(Process<StreamDriver<ClientProcess>>, String) -> F,
    ) -> Vec<String> {
        let root = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let plan = tokio::task::LocalSet::new().block_on(&runtime, async {
            let command = Command::new(env!("CARGO_BIN_EXE_reman-typescript"))
                .set_current_dir(root.path())
                .clear_env();
            let command = match self.identity {
                Some(url) => command.set_env(Self::IDENTITY_VARIABLE, url),
                None => command,
            };

            send(
                command.prepare(ClientProcess).unwrap().start().unwrap(),
                root.path().to_string_lossy().into_owned(),
            )
            .await
        });

        plan.steps
            .into_iter()
            .flat_map(|step| step.commands)
            .map(|command| command.into_command().format())
            .filter(|command| command.starts_with("npm publish"))
            .map(|command| command.replace(&Self::tarball(), "<tarball>"))
            .map(|command| command.replace(&Self::configuration(), "<configuration>"))
            .collect()
    }

    fn tarball() -> String {
        Path::new(Self::OUTPUT)
            .join("pad-1.0.0.tgz")
            .to_string_lossy()
            .into_owned()
    }

    fn configuration() -> String {
        Path::new(Self::OUTPUT)
            .join(".npmrc")
            .to_string_lossy()
            .into_owned()
    }

    fn create_package() -> PublishPackage {
        PublishPackage {
            package: Package {
                name: "pad".to_owned(),
                path: "".to_owned(),
                version: Some("1.0.0".to_owned()),
                version_group: None,
                dependencies: Vec::new(),
                references: Vec::new(),
                is_private: false,
                binary: false,
                library: true,
            },
            file: None,
        }
    }
}
