use std::collections::BTreeMap;

use reman_core::release::{PublishOptions, Publisher, VariableSet};
use reman_host_core::MemoryHost;
use reman_test_support::UploadScript;
use tempfile::TempDir;

use super::RepositoryFixture;

pub struct ScriptRepository {
    pub fixture: RepositoryFixture,
    pub script: UploadScript,
    pub registry: TempDir,
}

pub fn create_upload_diamond() -> RepositoryFixture {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "reman.toml",
            &format!(
                "{}\n[languages.rust]\npublish = true\n",
                RepositoryFixture::ROOT_FILE
            ),
        )
        .write_diamond();
    fixture
        .write_file(
            "rs/right/Cargo.toml",
            "[package]\nname = \"right\"\nversion = \"0.1.0\"\npublish = false\n\n[dependencies]\ncore = { path = \"../core\" }\n",
        )
        .write_release_record()
        .commit();

    fixture
}

#[test]
#[ignore = "the upload command of the tests' script registry"]
fn run_upload_helper() {
    UploadScript::run_helper();
}

impl ScriptRepository {
    /// The diamond, with the private `right`.
    pub fn new() -> Self {
        let registry = tempfile::tempdir().unwrap();
        let script = UploadScript::new(&registry, "support::publish::run_upload_helper");
        let fixture = RepositoryFixture::with_workers(vec![("script", script.create_worker())]);

        fixture
            .write_file(
                "reman.toml",
                &format!(
                    "{}\n[languages.rust]\npublish = true\npackage-manager = \"script\"\n",
                    RepositoryFixture::ROOT_FILE
                ),
            )
            .write_diamond();
        fixture
            .write_file(
                "rs/right/Cargo.toml",
                "[package]\nname = \"right\"\nversion = \"0.1.0\"\npublish = false\n\n[dependencies]\ncore = { path = \"../core\" }\n",
            )
            .write_release_record()
            .commit();

        ScriptRepository {
            fixture,
            script,
            registry,
        }
    }

    /// Adds registry and host tokens and returns the publication log.
    pub fn publish(&self, options: PublishOptions) -> anyhow::Result<String> {
        let mut log = Vec::new();
        let options = PublishOptions {
            variables: VariableSet::new(BTreeMap::from([
                (UploadScript::TOKEN_VARIABLE.to_owned(), "secret".to_owned()),
                (MemoryHost::TOKEN_VARIABLE.to_owned(), "token".to_owned()),
            ])),
            ..options
        };

        Publisher::new(&self.fixture.repository(), &options)?.publish(&mut log)?;

        Ok(String::from_utf8(log).unwrap())
    }

    /// Adds the host token and returns the publication log.
    pub fn publish_with(&self, variables: &[(&str, &str)]) -> anyhow::Result<String> {
        let mut log = Vec::new();
        let options = PublishOptions {
            variables: VariableSet::new(
                variables
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                    .chain([(MemoryHost::TOKEN_VARIABLE.to_owned(), "token".to_owned())])
                    .collect(),
            ),
            ..PublishOptions::default()
        };

        Publisher::new(&self.fixture.repository(), &options)?.publish(&mut log)?;

        Ok(String::from_utf8(log).unwrap())
    }
}
