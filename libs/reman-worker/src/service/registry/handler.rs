use std::sync::Arc;
use std::time::SystemTime;

use anyhow::Context;
use duplex_driver_process::ResponseWriter;
use reman_http::HttpClient;
use reman_pm_core::Registry;
use reman_protocol_provider::registry_provider::{
    self, ClassifyUploadFailure, ClassifyUploadFailureResponse, Failure, LookUpProgress,
    LookUpVersions,
};
use reman_schema::reman::UploadFailure;

use super::super::super::client::RemanClient;
use super::super::set::ServiceSet;

pub(super) struct RegistryHandler {
    pub(super) registries: ServiceSet<dyn Registry>,
    pub(super) reman: RemanClient<registry_provider::Worker>,
}

type Outcome<T> = Result<T, Failure>;

impl RegistryHandler {
    pub(super) fn look_up_versions(
        &self,
        message: &LookUpVersions<'_>,
        writer: &ResponseWriter<LookUpProgress>,
    ) -> Outcome<()> {
        let registry = self.registries.find(&message.registry)?;
        let client = self
            .reman
            .for_stream(registry.name(), writer, |until, reason| {
                LookUpProgress::Waiting { until, reason }
            });
        let listener = Arc::clone(client.listener());
        let http = HttpClient::new().with_notices(move |notice| listener(notice));

        for package in message.packages.iter() {
            let present = registry
                .has_version(&http, &client, &package.name, &package.version)
                .with_context(|| {
                    format!(
                        "looking up {} {} on {}",
                        package.name,
                        package.version,
                        registry.name()
                    )
                })?;

            writer.send(LookUpProgress::Presence { present })?;
        }

        Ok(())
    }

    pub(super) fn classify_upload_failure(
        &self,
        message: &ClassifyUploadFailure<'_>,
    ) -> Outcome<ClassifyUploadFailureResponse> {
        let failure = match self
            .registries
            .find(&message.registry)?
            .classify_failure(&message.output)
        {
            reman_pm_core::UploadFailure::RateLimit(time) => UploadFailure::RateLimit {
                retry_time: time
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .context("the retry time is before 1970")?
                    .as_secs()
                    .cast_signed(),
            },
            reman_pm_core::UploadFailure::Duplicate => UploadFailure::Duplicate,
            reman_pm_core::UploadFailure::Other => UploadFailure::Other,
        };

        Ok(ClassifyUploadFailureResponse { failure })
    }
}
