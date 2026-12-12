use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use reman_es_core::PathExt;
use reman_host_core::{Release, RemoteRepository};
use reman_pm_core::{HttpClient, PublishCommand, Registry};
use reman_vcs_core::{Checkout, CommitId};
use serde::Serialize;

use super::VariableTable;
use super::changelog::Changelog;
use crate::changes::ReleaseRecord;
use crate::repository::Repository;

#[derive(Debug, Serialize)]
pub struct Publication {
    pub id: String,
    pub name: String,
    pub version: String,
    pub tag: String,
    pub path: String,
    pub language: String,
    pub latest: bool,
    pub is_new: bool,
}

#[derive(Default)]
pub struct PublishOptions {
    pub dry_run: bool,
    pub draft: bool,
    pub offline: bool,
    pub variables: VariableTable,
}

struct Upload<'a> {
    workspace: usize,
    registry: &'a dyn Registry,
    nodes: Vec<usize>,
}

pub struct Publisher<'a> {
    repository: &'a Repository,
    options: &'a PublishOptions,
    git: Box<dyn Checkout>,
    host_repository: Option<Box<dyn RemoteRepository>>,
    record: ReleaseRecord,
}

impl<'a> Publisher<'a> {
    const RETRY_MARGIN: Duration = Duration::from_secs(5);

    pub fn new(repository: &'a Repository, options: &'a PublishOptions) -> Result<Self> {
        let folder = repository.changes();
        let Some(record) = folder.record()? else {
            bail!(
                "no {} yet: prepare a release first",
                folder.record_path().to_slash()
            );
        };
        let host_repository = match repository.host() {
            Some((host, name)) if !options.offline => {
                let token = host
                    .token_variables()
                    .iter()
                    .find_map(|variable| options.variables.get(variable));

                Some(host.connect(name, token.as_deref())?)
            }
            _ => None,
        };

        Ok(Publisher {
            repository,
            options,
            git: repository.open_checkout()?,
            host_repository,
            record,
        })
    }

    pub fn publish(&self, log: &mut dyn std::io::Write) -> Result<Vec<Publication>> {
        if !self.git.status()?.is_empty() {
            if !self.options.dry_run {
                bail!(
                    "the working tree has uncommitted changes: publish tags HEAD, so commit the release first"
                );
            }

            writeln!(
                log,
                "note: the working tree has uncommitted changes; a real run refuses to tag"
            )?;
        }

        let uploads = self.find_uploads()?;

        self.check_tokens(&uploads, log)?;

        for upload in &uploads {
            self.upload(upload, log)?;
        }

        let commit = self.git.head()?;
        let mut publications = Vec::new();

        for (index, node) in self.repository.projects() {
            if node.is_release_target()
                && let Some(publication) = self.publish_app(index, &commit, log)?
            {
                publications.push(publication);
            }
        }

        Ok(publications)
    }

    fn find_uploads(&self) -> Result<Vec<Upload<'a>>> {
        let mut uploads = Vec::<Upload<'a>>::new();

        for node_index in self.repository.node_order() {
            let node = &self.repository.nodes[node_index];
            let workspace = &self.repository.workspaces[node.workspace];
            let publishes = self
                .repository
                .languages
                .get(&node.language)
                .is_some_and(|table| table.publish);
            let Some(registry) = workspace
                .package_manager
                .as_ref()
                .and_then(|manager| manager.registry())
                .filter(|_| publishes && node.is_project() && !node.package.is_private)
            else {
                continue;
            };

            self.check_record_version(node_index)?;

            match uploads
                .iter_mut()
                .find(|upload| upload.workspace == node.workspace)
            {
                Some(upload) => upload.nodes.push(node_index),
                None => uploads.push(Upload {
                    workspace: node.workspace,
                    registry,
                    nodes: vec![node_index],
                }),
            }
        }

        Ok(uploads)
    }

    fn check_tokens(&self, uploads: &[Upload<'_>], log: &mut dyn std::io::Write) -> Result<()> {
        let mut token_requirements = Vec::<(String, &[&str])>::new();

        for upload in uploads {
            if !token_requirements
                .iter()
                .any(|(name, _)| name == upload.registry.name())
            {
                token_requirements.push((
                    upload.registry.name().to_owned(),
                    upload.registry.token_variables(),
                ));
            }
        }

        match self.repository.host() {
            Some((host, _)) => {
                token_requirements.push((host.name().to_owned(), host.token_variables()));
            }
            None if !self.options.dry_run => {
                bail!("publishing needs a host: link one and name its repository in [repository]")
            }
            None => {}
        }

        let unavailable_tokens = token_requirements
            .iter()
            .filter(|(_, variables)| {
                !variables.is_empty()
                    && variables
                        .iter()
                        .all(|variable| self.options.variables.get(variable).is_none())
            })
            .map(|(name, variables)| format!("{} ({name})", variables.join(" or ")))
            .collect::<Vec<_>>();

        if unavailable_tokens.is_empty() {
            return Ok(());
        }

        let source = self.options.variables.path().map_or_else(
            || "the environment leaves".to_owned(),
            |path| format!("the environment and {} leave", path.display()),
        );
        let message = format!(
            "publishing needs {}, which {source} unset",
            unavailable_tokens.join(", ")
        );

        if self.options.dry_run && self.options.variables.path().is_none() {
            writeln!(log, "note: {message}")?;

            return Ok(());
        }

        bail!(message)
    }

    fn upload(&self, upload: &Upload<'_>, log: &mut dyn std::io::Write) -> Result<()> {
        let workspace = &self.repository.workspaces[upload.workspace];
        let registry = upload.registry.name();
        let workspace_path = workspace.path.to_slash();
        let absolute_workspace_path = self.repository.root.join(&workspace.path);
        let mut absent = self.find_absent(upload, log)?;
        let mut is_prepared = false;

        while !absent.is_empty() {
            let packages = absent
                .iter()
                .map(|node| &self.repository.nodes[*node].package)
                .collect::<Vec<_>>();
            let command = upload.registry.publish_command(&packages);

            writeln!(
                log,
                "{}upload to {registry}: {}\n  in {}: {}",
                if self.options.dry_run { "would " } else { "" },
                self.format_packages(&absent),
                if workspace_path.is_empty() {
                    "."
                } else {
                    &workspace_path
                },
                command.format()
            )?;

            if self.options.dry_run {
                return Ok(());
            }

            if !is_prepared {
                upload
                    .registry
                    .prepare_publish(&absolute_workspace_path, &packages)
                    .with_context(|| format!("preparing the upload to {registry}"))?;
                is_prepared = true;
            }

            let (status, stderr) = self.run_publish_command(&command, &absolute_workspace_path)?;

            if status.success() {
                return Ok(());
            }

            let Some(retry_time) = upload
                .registry
                .parse_retry_time(&stderr)
                .filter(|_| !self.options.offline)
            else {
                bail!("`{}` failed ({status})", command.format());
            };

            writeln!(
                log,
                "{registry} limits uploads: waiting until {} to upload the packages it lacks",
                jiff::Timestamp::try_from(retry_time)?
            )?;
            std::thread::sleep(
                retry_time
                    .duration_since(SystemTime::now())
                    .unwrap_or_default()
                    + Self::RETRY_MARGIN,
            );
            absent = self.find_absent(upload, log)?;
        }

        Ok(())
    }

    fn find_absent(&self, upload: &Upload<'_>, log: &mut dyn std::io::Write) -> Result<Vec<usize>> {
        let registry = upload.registry.name();

        if self.options.offline {
            writeln!(
                log,
                "{registry}: not looked up (offline), so every package counts as absent"
            )?;

            return Ok(upload.nodes.clone());
        }

        let http = HttpClient::new();
        let mut absent = Vec::new();
        let mut present = Vec::new();

        for &node in &upload.nodes {
            let package = &self.repository.nodes[node].package;
            let version = package.version.as_deref().unwrap_or("");

            if upload
                .registry
                .has_version(&http, package, version)
                .with_context(|| format!("looking up {} {version} on {registry}", package.name))?
            {
                present.push(node);
            } else {
                absent.push(node);
            }
        }

        if !present.is_empty() {
            writeln!(log, "{registry} has {}", self.format_packages(&present))?;
        }

        Ok(absent)
    }

    fn format_packages(&self, nodes: &[usize]) -> String {
        nodes
            .iter()
            .map(|node| {
                let node = &self.repository.nodes[*node];

                format!(
                    "{} {}",
                    node.name,
                    node.package.version.as_deref().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn run_publish_command(
        &self,
        command: &PublishCommand,
        workspace: &Path,
    ) -> Result<(ExitStatus, String)> {
        let arguments = &command.arguments;
        let mut child = Command::new(&arguments[0])
            .args(&arguments[1..])
            .current_dir(workspace)
            .envs(self.options.variables.file_variables())
            .envs(command.environment_overrides.iter().cloned())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {}", arguments[0]))?;
        let mut child_stderr = child
            .stderr
            .take()
            .context("the stderr of the publish command")?;
        let mut stderr = Vec::new();
        let mut buffer = [0; 8192];

        loop {
            let count = child_stderr.read(&mut buffer)?;

            if count == 0 {
                break;
            }

            std::io::stderr().write_all(&buffer[..count])?;
            stderr.extend_from_slice(&buffer[..count]);
        }

        let status = child
            .wait()
            .with_context(|| format!("running {}", arguments[0]))?;

        Ok((status, String::from_utf8_lossy(&stderr).into_owned()))
    }

    fn check_record_version(&self, index: usize) -> Result<String> {
        let node = &self.repository.nodes[index];
        let version = node
            .package
            .version
            .clone()
            .with_context(|| format!("{} has no version", node.id))?;
        let record_version = self.record.versions.get(&node.id);

        if record_version != Some(&version) {
            bail!(
                "{} is at {version} but release.toml says {record_version:?}: prepare and commit the release first",
                node.id
            );
        }

        Ok(version)
    }

    fn publish_app(
        &self,
        index: usize,
        commit: &str,
        log: &mut dyn std::io::Write,
    ) -> Result<Option<Publication>> {
        let node = &self.repository.nodes[index];
        let version = self.check_record_version(index)?;
        let tag = self.repository.tag(index, &version);
        let latest = node.project.as_ref().is_some_and(|project| project.latest);
        let publication = Publication {
            id: node.id.clone(),
            name: node.name.clone(),
            version: version.clone(),
            tag: tag.clone(),
            path: node.path().to_slash(),
            language: node.language.name().to_owned(),
            latest,
            is_new: true,
        };

        let changelog = std::fs::read_to_string(self.repository.root.join(node.changelog()))
            .unwrap_or_default();
        let notes = Changelog::new(&changelog)
            .notes_of(&version)
            .unwrap_or_default();
        let title = format!("{} {version}", node.name);
        let release = Release {
            tag: &tag,
            commit,
            title: &title,
            notes: &notes,
            draft: self.options.draft,
            latest,
        };
        let log_action = if self.options.dry_run {
            "would create: "
        } else {
            "creating: "
        };
        let release_attributes = format!(
            "{}{}",
            if release.draft { " (draft)" } else { "" },
            if release.latest { " (latest)" } else { "" },
        );

        if let Some(tag_commit) = self.git.tag_commit(&tag)? {
            if tag_commit != commit {
                if !self.git.is_ancestor(&tag_commit, commit)? {
                    bail!(
                        "the tag {tag} names {}, which HEAD {} doesn't contain: publish from a commit that contains it, or delete the tag",
                        CommitId::short(&tag_commit),
                        CommitId::short(commit)
                    );
                }

                writeln!(
                    log,
                    "released before: {tag} names the earlier commit {}",
                    CommitId::short(&tag_commit)
                )?;

                return Ok(None);
            }

            let Some(host_repository) = &self.host_repository else {
                writeln!(
                    log,
                    "tagged at HEAD already: {tag} (its release is not looked up offline)"
                )?;

                return Ok(Some(Publication {
                    is_new: false,
                    ..publication
                }));
            };

            if host_repository.has_release(&tag)? {
                writeln!(log, "tagged and released at HEAD already: {tag}")?;

                return Ok(Some(Publication {
                    is_new: false,
                    ..publication
                }));
            }

            writeln!(
                log,
                "{log_action}release \"{title}\" of the tag {tag}, which names HEAD{release_attributes}"
            )?;

            if !self.options.dry_run {
                host_repository.create_release(&release)?;
            }

            return Ok(Some(publication));
        }

        if self.has_tag(&tag)? {
            bail!(
                "{} has the tag {tag}, which the checkout lacks: fetch the tags (`git fetch --tags`) and publish again",
                self.repository
                    .host()
                    .map_or("the host", |(_, repository)| repository)
            );
        }

        writeln!(
            log,
            "{log_action}tag {tag} at {} and release \"{title}\" on {}{release_attributes}",
            CommitId::short(commit),
            self.repository
                .host()
                .map_or("no host", |(_, repository)| repository),
        )?;

        if !self.options.dry_run {
            let host_repository = self
                .host_repository
                .as_ref()
                .context("publishing needs the host (drop --offline)")?;

            host_repository.create_tag(&release)?;
            host_repository.create_release(&release)?;
        }

        Ok(Some(publication))
    }

    fn has_tag(&self, tag: &str) -> Result<bool> {
        self.host_repository
            .as_ref()
            .map_or(Ok(false), |host_repository| host_repository.has_tag(tag))
    }
}
