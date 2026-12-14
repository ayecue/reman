use std::path::PathBuf;

use anyhow::{Result, bail};
use reman_protocol_client::host_client::{
    self, CreateReleases, CreateReleasesProgress, CreateTags, CreateTagsProgress, FindRepository,
    ReadReleases, ReadReleasesProgress, UploadAssets, UploadAssetsProgress,
};
use reman_schema::reman;
use reman_worker_manager::{CredentialDescription, WorkerKind};

use crate::worker::WorkerHandle;

pub struct Host {
    description: CredentialDescription,
    worker: WorkerHandle,
}

pub struct HostedRepository<'h> {
    pub host: &'h Host,
    pub name: String,
}

pub struct Release<'a> {
    pub tag: &'a str,
    pub commit: &'a str,
    pub title: &'a str,
    pub notes: &'a str,
    pub draft: bool,
    pub latest: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReleaseState {
    pub has_tag: bool,
    pub has_release: bool,
    pub assets: Vec<String>,
}

impl Host {
    pub fn new(description: &CredentialDescription, worker: WorkerHandle) -> Self {
        Host {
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

    pub fn find_repository(&self, remote_url: &str) -> Result<Option<String>> {
        Ok(self
            .worker
            .call::<host_client::Reman, _, _>(FindRepository {
                host: self.name().to_owned().into(),
                remote_url: remote_url.to_owned().into(),
            })?
            .repository)
    }

    pub fn set_token(&self, token: &str) -> Result<()> {
        self.worker.set_token(WorkerKind::Host, self.name(), token)
    }

    pub fn connect(&self, name: &str) -> HostedRepository<'_> {
        HostedRepository {
            host: self,
            name: name.to_owned(),
        }
    }
}

impl HostedRepository<'_> {
    /// Results correspond to `tags` by position.
    pub fn read_releases(&self, tags: &[String]) -> Result<Vec<ReleaseState>> {
        let worker = &self.host.worker;
        let mut releases = Vec::new();

        worker.call_stream::<host_client::Reman, _, _>(
            ReadReleases {
                host: self.host.name().to_owned().into(),
                repository: self.name.clone().into(),
                tags: tags.to_vec().into(),
            },
            &mut |progress| match progress {
                ReadReleasesProgress::Release { state } => releases.push(ReleaseState {
                    has_tag: state.has_tag,
                    has_release: state.has_release,
                    assets: state.assets,
                }),
                ReadReleasesProgress::Waiting { until, reason } => worker.log_wait(until, reason),
            },
        )?;

        if releases.len() != tags.len() {
            bail!(
                "the worker {} responded with {} release lookups for {} tags",
                worker.name(),
                releases.len(),
                tags.len()
            );
        }

        Ok(releases)
    }

    pub fn create_tags(&self, releases: &[Release<'_>]) -> Result<()> {
        let worker = &self.host.worker;

        worker.call_stream::<host_client::Reman, _, _>(
            CreateTags {
                host: self.host.name().to_owned().into(),
                repository: self.name.clone().into(),
                releases: Self::convert(releases).into(),
            },
            &mut |progress| match progress {
                CreateTagsProgress::Tag { .. } => {}
                CreateTagsProgress::Waiting { until, reason } => worker.log_wait(until, reason),
            },
        )
    }

    pub fn create_releases(&self, releases: &[Release<'_>]) -> Result<()> {
        let worker = &self.host.worker;

        worker.call_stream::<host_client::Reman, _, _>(
            CreateReleases {
                host: self.host.name().to_owned().into(),
                repository: self.name.clone().into(),
                releases: Self::convert(releases).into(),
            },
            &mut |progress| match progress {
                CreateReleasesProgress::Release { .. } => {}
                CreateReleasesProgress::Waiting { until, reason } => worker.log_wait(until, reason),
            },
        )
    }

    /// Names and absolute paths.
    pub fn upload_assets(&self, tag: &str, assets: &[(String, PathBuf)]) -> Result<()> {
        let worker = &self.host.worker;

        worker.call_stream::<host_client::Reman, _, _>(
            UploadAssets {
                host: self.host.name().to_owned().into(),
                repository: self.name.clone().into(),
                tag: tag.to_owned().into(),
                assets: assets
                    .iter()
                    .map(|(name, path)| reman::Asset {
                        name: name.clone(),
                        path: path.to_string_lossy().into_owned(),
                    })
                    .collect::<Vec<_>>()
                    .into(),
            },
            &mut |progress| match progress {
                UploadAssetsProgress::Asset { .. } => {}
                UploadAssetsProgress::Waiting { until, reason } => worker.log_wait(until, reason),
            },
        )
    }

    fn convert(releases: &[Release<'_>]) -> Vec<reman::Release> {
        releases
            .iter()
            .map(|release| reman::Release {
                tag: release.tag.to_owned(),
                commit: release.commit.to_owned(),
                title: release.title.to_owned(),
                notes: release.notes.to_owned(),
                draft: release.draft,
                latest: release.latest,
            })
            .collect()
    }
}
