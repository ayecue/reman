use std::path::PathBuf;

use anyhow::{Result, bail};
use reman_es_core::{Command, Package};
use reman_pm_core::{PublishAuthentication, PublishPlan, PublishRequest, PublishStep};

use super::registry::NpmRegistry;

pub struct NpmPublication<'a> {
    /// `npm` or `pnpm`.
    pub pack_program: &'a str,
}

impl NpmPublication<'_> {
    const CONFIGURATION: &str = ".npmrc";

    fn read_environment_authentication() -> PublishAuthentication {
        let uses_identity = std::env::var_os(NpmRegistry::IDENTITY_VARIABLE).is_some();

        PublishAuthentication {
            uses_token: !uses_identity,
            uses_identity,
        }
    }

    /// `@scope/name` 1.0.0 packs to `scope-name-1.0.0.tgz`.
    pub fn name_file(package: &Package) -> Option<String> {
        let version = package.version.as_deref()?;
        let name = package.name.trim_start_matches('@').replace('/', "-");

        Some(format!("{name}-{version}.tgz"))
    }

    pub fn create_plan(&self, request: &PublishRequest<'_>) -> Result<PublishPlan> {
        if request.registry != NpmRegistry::NAME {
            bail!(
                "npm's registry is the only one {} publishes to",
                self.pack_program
            );
        }

        let authentication = request
            .authentication
            .unwrap_or_else(Self::read_environment_authentication);
        let configuration = request.output.join(Self::CONFIGURATION);
        let mut steps = Vec::new();

        for publish in &request.packages {
            let package = publish.package;
            let Some(file_name) = Self::name_file(package) else {
                bail!("{} has no version", package.name);
            };
            let mut commands = Vec::new();
            let tarball = match &publish.file {
                Some(file) => file.clone(),
                None => {
                    commands.push(
                        Command::new(self.pack_program, package.path.clone())
                            .arguments(["pack", "--pack-destination"])
                            .argument(request.output.to_string_lossy()),
                    );

                    request.output.join(&file_name)
                }
            };
            let mut publish_command = Command::new("npm", PathBuf::new())
                .argument("publish")
                .argument(tarball.to_string_lossy());

            if authentication.uses_token {
                publish_command = publish_command
                    .argument("--userconfig")
                    .argument(configuration.to_string_lossy());
            }

            // Without an identity, `publishConfig.provenance` would make npm fail.
            publish_command = publish_command.argument(if authentication.uses_identity {
                "--provenance"
            } else {
                "--provenance=false"
            });

            commands.push(publish_command);
            steps.push(PublishStep {
                packages: vec![package.name.clone()],
                commands,
            });
        }

        let files = if authentication.uses_token {
            vec![(
                configuration,
                NpmRegistry::NPMJS.create_token_configuration(),
            )]
        } else {
            Vec::new()
        };

        Ok(PublishPlan {
            removals: Vec::new(),
            files,
            steps,
        })
    }
}
