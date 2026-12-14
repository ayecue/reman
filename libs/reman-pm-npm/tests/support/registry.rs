use std::path::{Path, PathBuf};

use reman_pm_core::{PublishAuthentication, PublishPackage, PublishRequest};
use reman_pm_npm::NpmPublication;
use reman_test_support::RepositoryFixture;

pub struct NpmPlan;

impl NpmPlan {
    const OUTPUT: &str = "/tmp/out";

    pub fn create(authentication: PublishAuthentication) -> (Vec<String>, Vec<PathBuf>) {
        let package = RepositoryFixture::create_package("@typeport/core", "ts/core");
        let request = PublishRequest {
            root: Path::new("/repository"),
            registry: "npm",
            workspace: Path::new(""),
            packages: vec![PublishPackage {
                package: &package,
                file: None,
            }],
            output: Path::new(Self::OUTPUT),
            authentication: Some(authentication),
        };
        let plan = NpmPublication {
            pack_program: "npm",
        }
        .create_plan(&request)
        .unwrap();

        (
            plan.steps[0]
                .commands
                .iter()
                .map(|command| command.format())
                .collect(),
            plan.files.into_iter().map(|(path, _)| path).collect(),
        )
    }

    pub fn tarball() -> PathBuf {
        Path::new(Self::OUTPUT).join("typeport-core-1.0.0.tgz")
    }

    pub fn configuration() -> PathBuf {
        Path::new(Self::OUTPUT).join(".npmrc")
    }
}
