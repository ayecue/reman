use std::time::{Duration, SystemTime};

use anyhow::{Result, bail};
use reman_protocol_client::registry_client::{
    self, ClassifyUploadFailure, LookUpProgress, LookUpVersions,
};
use reman_schema::reman;
use reman_worker_manager::{CredentialDescription, WorkerKind};

use crate::worker::WorkerHandle;

pub struct Registry {
    description: CredentialDescription,
    worker: WorkerHandle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UploadFailure {
    RateLimit(SystemTime),
    Duplicate,
    Other,
}

impl Registry {
    pub fn new(description: &CredentialDescription, worker: WorkerHandle) -> Self {
        Registry {
            description: description.clone(),
            worker,
        }
    }

    pub fn name(&self) -> &str {
        &self.description.name
    }

    /// Any variable can supply the token.
    pub fn token_variables(&self) -> &[String] {
        &self.description.token_variables
    }

    /// Variables whose presence lets the upload commands authenticate without a token.
    pub fn identity_variables(&self) -> &[String] {
        &self.description.identity_variables
    }

    pub fn set_token(&self, token: &str) -> Result<()> {
        self.worker
            .set_token(WorkerKind::Registry, self.name(), token)
    }

    pub fn look_up(&self, packages: &[(&str, &str)]) -> Result<Vec<bool>> {
        let worker = &self.worker;
        let mut presence = Vec::new();

        worker.call_stream::<registry_client::Reman, _, _>(
            LookUpVersions {
                registry: self.name().to_owned().into(),
                packages: packages
                    .iter()
                    .map(|(name, version)| reman::RegistryPackage {
                        name: (*name).to_owned(),
                        version: (*version).to_owned(),
                    })
                    .collect::<Vec<_>>()
                    .into(),
            },
            &mut |progress| match progress {
                LookUpProgress::Presence { present } => presence.push(present),
                LookUpProgress::Waiting { until, reason } => worker.log_wait(until, reason),
            },
        )?;

        if presence.len() != packages.len() {
            bail!(
                "the worker {} responded with {} lookups for {} packages",
                worker.name(),
                presence.len(),
                packages.len()
            );
        }

        Ok(presence)
    }

    pub fn classify_failure(&self, output: &str) -> Result<UploadFailure> {
        let response = self
            .worker
            .call::<registry_client::Reman, _, _>(ClassifyUploadFailure {
                registry: self.name().to_owned().into(),
                output: output.to_owned().into(),
            })?;

        Ok(match response.failure {
            reman::UploadFailure::RateLimit { retry_time } => UploadFailure::RateLimit(
                SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(retry_time)?),
            ),
            reman::UploadFailure::Duplicate => UploadFailure::Duplicate,
            reman::UploadFailure::Other => UploadFailure::Other,
        })
    }
}
