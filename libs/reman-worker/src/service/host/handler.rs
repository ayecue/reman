use std::path::Path;
use std::sync::Arc;

use duplex_driver_process::ResponseWriter;
use reman_host_core::{Host, RemoteRepository};
use reman_protocol_provider::host_provider::{
    self, CreateReleases, CreateReleasesProgress, CreateTags, CreateTagsProgress, Failure,
    FindRepository, FindRepositoryResponse, ReadReleases, ReadReleasesProgress, UploadAssets,
    UploadAssetsProgress,
};
use reman_schema::reman::{Release, ReleaseState};

use super::super::super::client::RemanClient;
use super::super::set::ServiceSet;

pub(super) struct HostHandler {
    pub(super) hosts: ServiceSet<dyn Host>,
    pub(super) reman: RemanClient<host_provider::Worker>,
}

type Outcome<T> = Result<T, Failure>;

impl HostHandler {
    pub(super) fn run_on_repository(
        &self,
        host: &str,
        repository: &str,
        client: RemanClient<host_provider::Worker>,
        call: impl FnOnce(&dyn RemoteRepository) -> anyhow::Result<()>,
    ) -> Outcome<()> {
        let host = self.hosts.find(host)?;
        let client = Arc::new(client);

        host.connect(repository, client)
            .and_then(|repository| call(&*repository))
            .map_err(Failure::from)
    }

    pub(super) fn convert_release(release: &Release) -> reman_host_core::Release<'_> {
        reman_host_core::Release {
            tag: &release.tag,
            commit: &release.commit,
            title: &release.title,
            notes: &release.notes,
            draft: release.draft,
            latest: release.latest,
        }
    }

    pub(super) fn find_repository(
        &self,
        message: &FindRepository<'_>,
    ) -> Outcome<FindRepositoryResponse> {
        Ok(FindRepositoryResponse {
            repository: self
                .hosts
                .find(&message.host)?
                .find_repository(&message.remote_url),
        })
    }

    pub(super) fn read_releases(
        &self,
        message: &ReadReleases<'_>,
        writer: &ResponseWriter<ReadReleasesProgress>,
    ) -> Outcome<()> {
        let client = self
            .reman
            .for_stream(&message.host, writer, |until, reason| {
                ReadReleasesProgress::Waiting { until, reason }
            });

        self.run_on_repository(&message.host, &message.repository, client, |repository| {
            for tag in message.tags.iter() {
                let has_release = repository.has_release(tag)?;

                writer.send(ReadReleasesProgress::Release {
                    state: ReleaseState {
                        has_tag: repository.has_tag(tag)?,
                        has_release,
                        assets: if has_release {
                            repository.release_assets(tag)?
                        } else {
                            Vec::new()
                        },
                    },
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn create_tags(
        &self,
        message: &CreateTags<'_>,
        writer: &ResponseWriter<CreateTagsProgress>,
    ) -> Outcome<()> {
        let client = self
            .reman
            .for_stream(&message.host, writer, |until, reason| {
                CreateTagsProgress::Waiting { until, reason }
            });

        self.run_on_repository(&message.host, &message.repository, client, |repository| {
            for release in message.releases.iter() {
                repository.create_tag(&Self::convert_release(release))?;
                writer.send(CreateTagsProgress::Tag {
                    tag: release.tag.clone(),
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn create_releases(
        &self,
        message: &CreateReleases<'_>,
        writer: &ResponseWriter<CreateReleasesProgress>,
    ) -> Outcome<()> {
        let client = self
            .reman
            .for_stream(&message.host, writer, |until, reason| {
                CreateReleasesProgress::Waiting { until, reason }
            });

        self.run_on_repository(&message.host, &message.repository, client, |repository| {
            for release in message.releases.iter() {
                repository.create_release(&Self::convert_release(release))?;
                writer.send(CreateReleasesProgress::Release {
                    tag: release.tag.clone(),
                })?;
            }

            Ok(())
        })
    }

    pub(super) fn upload_assets(
        &self,
        message: &UploadAssets<'_>,
        writer: &ResponseWriter<UploadAssetsProgress>,
    ) -> Outcome<()> {
        let client = self
            .reman
            .for_stream(&message.host, writer, |until, reason| {
                UploadAssetsProgress::Waiting { until, reason }
            });

        self.run_on_repository(&message.host, &message.repository, client, |repository| {
            for asset in message.assets.iter() {
                repository.upload_asset(&message.tag, &asset.name, Path::new(&asset.path))?;
                writer.send(UploadAssetsProgress::Asset {
                    name: asset.name.clone(),
                })?;
            }

            Ok(())
        })
    }
}
