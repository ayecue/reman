use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use reman_es_core::{Argument, Command as ReleaseCommand, PathExt};
use reman_worker_manager::ExitDescription;
use serde::Serialize;

use super::VariableSet;
use super::assets::ReleaseAssetSet;
use super::changelog::Changelog;
use super::package_files::PackageFileFolder;
use crate::changes::ReleaseRecord;
use crate::checkout::{Checkout, CommitId};
use crate::host::{Host, HostedRepository, Release, ReleaseState};
use crate::package_manager::{PackageManager, PublishStep};
use crate::registry::{Registry, UploadFailure};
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
    pub variables: VariableSet,
    /// A folder of package files to upload instead of packing the packages from their sources.
    pub packages: Option<PathBuf>,
    /// Publication targets; `None` selects all registries and the host.
    pub selection: Option<PublishSelection>,
}

#[derive(Clone, Debug, Default)]
pub struct PublishSelection {
    pub registries: Vec<String>,
    /// Whether to create the host's tags, releases and assets.
    pub host: bool,
}

impl PublishOptions {
    fn includes_host(&self) -> bool {
        self.selection
            .as_ref()
            .is_none_or(|selection| selection.host)
    }
}

struct Upload<'a> {
    workspace: usize,
    manager: &'a PackageManager,
    registry: &'a Registry,
    nodes: Vec<usize>,
    package_files: BTreeMap<usize, PathBuf>,
}

/// How an upload's commands authenticate: a token wins, and the CI's identity attests the packages alongside it, or
/// authenticates alone.
struct UploadAuthentication {
    token: Option<String>,
    identity_variable: Option<String>,
}

enum StepOutcome {
    Complete,
    Duplicate,
    RateLimit(SystemTime),
    Failure(String),
}

struct AppRelease {
    index: usize,
    tag: String,
    assets: BTreeMap<String, PathBuf>,
}

pub struct Publisher<'a> {
    repository: &'a Repository,
    options: &'a PublishOptions,
    git: Checkout,
    host: Option<(&'a Host, String)>,
    host_repository: Option<HostedRepository<'a>>,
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
        // A dry run offline creates nothing on the host, so it needs no hosted repository.
        let host = match (options.includes_host(), options.dry_run, options.offline) {
            (false, _, _) | (true, true, true) => None,
            (true, true, false) => repository.host()?,
            (true, false, _) => Some(repository.require_host()?),
        };
        let host_repository = match &host {
            Some((host, name)) if !options.offline => {
                if let Some(token) = Self::find_variable(options, host.token_variables()) {
                    host.set_token(&token)?;
                }

                Some(host.connect(name))
            }
            _ => None,
        };

        Ok(Publisher {
            repository,
            options,
            git: repository.open_checkout()?,
            host,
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

        // The assets and package files are checked before anything is uploaded.
        let apps = self
            .repository
            .projects()
            .filter(|(_, node)| node.is_release_target())
            .map(|(index, node)| {
                let assets = node
                    .project
                    .as_ref()
                    .map(|project| ReleaseAssetSet::collect(&self.repository.root, &project.assets))
                    .transpose()
                    .with_context(|| format!("the assets of {}", node.id))?
                    .unwrap_or_default();

                Ok(AppRelease {
                    index,
                    tag: self
                        .repository
                        .tag(index, &self.check_record_version(index)?),
                    assets,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut uploads = self.find_uploads()?;

        if let Some(folder) = &self.options.packages {
            self.assign_package_files(&mut uploads, &PackageFileFolder::read(folder)?)?;
        }

        if let Some(selection) = &self.options.selection {
            uploads = Self::select_uploads(uploads, selection)?;
        }

        self.check_prebuilt_files(&uploads)?;
        self.check_tokens(&uploads, log)?;

        for upload in &uploads {
            self.upload(upload, &self.find_authentication(upload.registry), log)?;
        }

        if !self.options.includes_host() {
            writeln!(
                log,
                "the tags, releases and assets on the host wait for a run with --host"
            )?;

            return Ok(Vec::new());
        }

        let commit = self.git.head()?;
        let states = self.read_release_states(&apps)?;
        let mut publications = Vec::new();

        for app in &apps {
            if let Some(publication) = self.publish_app(app, &commit, states.get(&app.tag), log)? {
                publications.push(publication);
            }
        }

        Ok(publications)
    }

    fn assign_package_files(
        &self,
        uploads: &mut [Upload<'_>],
        folder: &PackageFileFolder,
    ) -> Result<()> {
        let mut names = Vec::new();

        for upload in uploads.iter() {
            let packages = upload
                .nodes
                .iter()
                .map(|node| &self.repository.nodes[*node].package)
                .collect::<Vec<_>>();

            names.extend(upload.manager.name_package_files(&packages)?);
        }

        let mut files = folder.assign(&names)?.into_iter();

        for upload in uploads {
            for node in &upload.nodes {
                if let Some(file) = files.next().flatten() {
                    upload.package_files.insert(*node, file);
                }
            }
        }

        Ok(())
    }

    /// A selected registry that no upload goes to is an error, since it is likely a mistyped name.
    fn select_uploads<'u>(
        uploads: Vec<Upload<'u>>,
        selection: &PublishSelection,
    ) -> Result<Vec<Upload<'u>>> {
        for registry in &selection.registries {
            if !uploads
                .iter()
                .any(|upload| upload.registry.name() == registry)
            {
                let registries = uploads
                    .iter()
                    .map(|upload| upload.registry.name())
                    .collect::<BTreeSet<_>>();

                if registries.is_empty() {
                    bail!("no released package publishes to {registry}, or to any registry");
                }

                bail!(
                    "no released package publishes to {registry}; they publish to {}",
                    registries.into_iter().collect::<Vec<_>>().join(", ")
                );
            }
        }

        Ok(uploads
            .into_iter()
            .filter(|upload| {
                selection
                    .registries
                    .iter()
                    .any(|registry| registry == upload.registry.name())
            })
            .collect())
    }

    fn check_prebuilt_files(&self, uploads: &[Upload<'_>]) -> Result<()> {
        let mut absent_files = Vec::new();

        for upload in uploads {
            for node_index in &upload.nodes {
                let node = &self.repository.nodes[*node_index];

                if !node
                    .project
                    .as_ref()
                    .is_some_and(|project| project.prebuilt)
                    || upload.package_files.contains_key(node_index)
                {
                    continue;
                }

                let Some(file_name) = upload
                    .manager
                    .name_package_files(&[&node.package])?
                    .into_iter()
                    .flatten()
                    .next()
                else {
                    bail!(
                        "{} is prebuilt, but {} names no package file for it",
                        node.id,
                        upload.manager.name()
                    );
                };

                absent_files.push(format!("{} ({file_name})", node.id));
            }
        }

        if absent_files.is_empty() {
            return Ok(());
        }

        match &self.options.packages {
            Some(folder) => bail!(
                "{} lacks the files of prebuilt packages, which never upload from their sources: {}",
                folder.display(),
                absent_files.join(", ")
            ),
            None => bail!(
                "prebuilt packages upload only from their files: pass `--packages <folder>` with {}",
                absent_files.join(", ")
            ),
        }
    }

    fn find_uploads(&self) -> Result<Vec<Upload<'a>>> {
        let mut uploads = Vec::<Upload<'a>>::new();

        for node_index in self.repository.node_order() {
            let node = &self.repository.nodes[node_index];
            let workspace = &self.repository.workspaces[node.workspace];
            let table = self.repository.languages.get(&node.language);
            let publishes = table.is_some_and(|table| table.publish);
            let Some((manager, registry)) = workspace
                .package_manager
                .as_ref()
                .and_then(|manager| {
                    let registry = table
                        .and_then(|table| table.registry.as_deref())
                        .or(manager.registry())?;

                    Some((manager, registry))
                })
                .filter(|_| publishes && node.is_project() && !node.package.is_private)
            else {
                continue;
            };
            let registry = self
                .repository
                .reman
                .find_registry(registry)
                .with_context(|| {
                    format!(
                        "{} publishes to {registry}, which no worker serves",
                        manager.name()
                    )
                })?;

            self.check_record_version(node_index)?;

            match uploads
                .iter_mut()
                .find(|upload| upload.workspace == node.workspace)
            {
                Some(upload) => upload.nodes.push(node_index),
                None => uploads.push(Upload {
                    workspace: node.workspace,
                    manager,
                    registry,
                    nodes: vec![node_index],
                    package_files: BTreeMap::new(),
                }),
            }
        }

        Ok(uploads)
    }

    fn check_tokens(&self, uploads: &[Upload<'_>], log: &mut dyn std::io::Write) -> Result<()> {
        let mut token_requirements = Vec::<(String, &[String])>::new();

        for upload in uploads {
            let authentication = self.find_authentication(upload.registry);

            match (&authentication.token, &authentication.identity_variable) {
                (Some(_), Some(variable)) => {
                    writeln!(
                        log,
                        "{} uploads with its token and attests through the CI's identity ({variable} is set)",
                        upload.registry.name()
                    )?;

                    continue;
                }
                (None, Some(variable)) => {
                    writeln!(
                        log,
                        "{} uploads through the CI's identity ({variable} is set), without a token",
                        upload.registry.name()
                    )?;

                    continue;
                }
                (Some(_), None) => continue,
                (None, None) => {}
            }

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

        if let Some(host) = self
            .find_token_host()
            .filter(|_| self.options.includes_host())
        {
            token_requirements.push((host.name().to_owned(), host.token_variables()));
        }

        let unavailable_tokens = token_requirements
            .iter()
            .filter(|(_, variables)| {
                !variables.is_empty()
                    && variables
                        .iter()
                        .all(|variable| self.options.variables.resolve(variable).is_none())
            })
            .map(|(name, variables)| format!("{} ({name})", variables.join(" or ")))
            .collect::<Vec<_>>();

        if unavailable_tokens.is_empty() {
            return Ok(());
        }

        let source = self.options.variables.path().map_or_else(
            || "the environment does".to_owned(),
            |path| format!("the environment and {} do", path.display()),
        );
        let message = format!(
            "publishing needs {}, but {source} not set them",
            unavailable_tokens.join(", ")
        );

        if self.options.dry_run && self.options.variables.path().is_none() {
            writeln!(log, "note: {message}")?;

            return Ok(());
        }

        bail!(message)
    }

    /// After a failed step reman looks the packages up again: a rate limit waits and uploads what the registry
    /// lacks, a version the registry has counts as published, and any other failure stops unless the registry has
    /// the step's packages after all.
    fn upload(
        &self,
        upload: &Upload<'_>,
        authentication: &UploadAuthentication,
        log: &mut dyn std::io::Write,
    ) -> Result<()> {
        let workspace = &self.repository.workspaces[upload.workspace];
        let registry = upload.registry.name();
        let token = authentication.token.as_deref();
        let output = Self::create_output_path();
        let mut absent = self.find_absent(upload, log)?;
        let mut is_output_ready = false;

        'upload: while !absent.is_empty() {
            let packages = absent
                .iter()
                .map(|node| {
                    (
                        &self.repository.nodes[*node].package,
                        upload.package_files.get(node).cloned(),
                    )
                })
                .collect::<Vec<_>>();
            let plan = upload
                .manager
                .create_publish_plan(
                    registry,
                    &workspace.path,
                    &packages,
                    &output,
                    authentication.token.is_some(),
                    authentication.identity_variable.is_some(),
                )
                .with_context(|| format!("planning the upload to {registry}"))?;

            writeln!(
                log,
                "{}upload to {registry}: {}",
                if self.options.dry_run { "would " } else { "" },
                self.format_packages(&absent),
            )?;

            for command in plan.steps.iter().flat_map(|step| &step.commands) {
                writeln!(
                    log,
                    "  in {}: {}",
                    command.describe_folder(),
                    command.format()
                )?;
            }

            if self.options.dry_run {
                return Ok(());
            }

            if !is_output_ready {
                for removal in &plan.removals {
                    Self::remove(removal)
                        .with_context(|| format!("preparing the upload to {registry}"))?;
                }

                std::fs::create_dir_all(&output)
                    .with_context(|| format!("creating {}", output.display()))?;
                is_output_ready = true;
            }

            for (path, text) in &plan.files {
                std::fs::write(path, text)
                    .with_context(|| format!("writing {}", path.display()))?;
            }

            for step in &plan.steps {
                match self.run_step(step, upload, token)? {
                    StepOutcome::Complete => {}
                    StepOutcome::Duplicate => {
                        writeln!(log, "{registry} has {} already", step.packages.join(", "))?;
                    }
                    StepOutcome::RateLimit(retry_time) => {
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

                        continue 'upload;
                    }
                    StepOutcome::Failure(failure) => {
                        absent = self.find_absent(upload, log)?;

                        if absent.iter().any(|node| {
                            step.packages
                                .contains(&self.repository.nodes[*node].package.name)
                        }) {
                            bail!(failure);
                        }

                        writeln!(
                            log,
                            "{failure}, but {registry} has {} now",
                            step.packages.join(", ")
                        )?;
                    }
                }
            }

            break;
        }

        if is_output_ready {
            Self::remove(&output)?;
        }

        Ok(())
    }

    fn run_step(
        &self,
        step: &PublishStep,
        upload: &Upload<'_>,
        token: Option<&str>,
    ) -> Result<StepOutcome> {
        for command in &step.commands {
            let (status, stderr) = self.run_command(command, upload.registry, token)?;

            if status.success() {
                continue;
            }

            let failure = format!(
                "`{}` failed ({})",
                command.format(),
                ExitDescription::from_status(status)
            );

            return Ok(match upload.registry.classify_failure(&stderr)? {
                UploadFailure::Duplicate => StepOutcome::Duplicate,
                UploadFailure::RateLimit(retry_time) if !self.options.offline => {
                    StepOutcome::RateLimit(retry_time)
                }
                UploadFailure::RateLimit(_) | UploadFailure::Other => StepOutcome::Failure(failure),
            });
        }

        Ok(StepOutcome::Complete)
    }

    /// Unique per upload.
    fn create_output_path() -> PathBuf {
        static UPLOAD_SEQUENCE: AtomicU64 = AtomicU64::new(0);

        std::env::temp_dir().join("reman-packages").join(format!(
            "{}-{}",
            std::process::id(),
            UPLOAD_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn remove(path: &Path) -> Result<()> {
        if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else if path.exists() {
            std::fs::remove_file(path)
        } else {
            return Ok(());
        }
        .with_context(|| format!("removing {}", path.display()))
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

        if let Some(token) = Self::find_variable(self.options, upload.registry.token_variables()) {
            upload.registry.set_token(&token)?;
        }

        let packages = upload
            .nodes
            .iter()
            .map(|node| {
                let package = &self.repository.nodes[*node].package;

                (
                    package.name.as_str(),
                    package.version.as_deref().unwrap_or_default(),
                )
            })
            .collect::<Vec<_>>();
        let presence = upload.registry.look_up(&packages)?;
        let (present, absent) = upload
            .nodes
            .iter()
            .zip(presence)
            .partition::<Vec<_>, _>(|(_, is_present)| *is_present);
        let present = present
            .into_iter()
            .map(|(node, _)| *node)
            .collect::<Vec<_>>();
        let absent = absent
            .into_iter()
            .map(|(node, _)| *node)
            .collect::<Vec<_>>();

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

    fn find_authentication(&self, registry: &Registry) -> UploadAuthentication {
        UploadAuthentication {
            token: Self::find_variable(self.options, registry.token_variables()),
            identity_variable: registry
                .identity_variables()
                .iter()
                .find(|variable| self.options.variables.resolve(variable).is_some())
                .cloned(),
        }
    }

    fn find_variable(options: &PublishOptions, variables: &[String]) -> Option<String> {
        variables
            .iter()
            .find_map(|variable| options.variables.resolve(variable))
    }

    /// Each token variable of the registry contains its token, for configurations that read one of them.
    fn run_command(
        &self,
        command: &ReleaseCommand,
        registry: &Registry,
        token: Option<&str>,
    ) -> Result<(ExitStatus, String)> {
        let arguments = command
            .arguments
            .iter()
            .map(|argument| match argument {
                Argument::Text(text) => Ok(text.clone()),
                Argument::Variable(name) => {
                    self.options.variables.resolve(name).with_context(|| {
                        format!("`{}` needs {name}, which is unset", command.format())
                    })
                }
            })
            .collect::<Result<Vec<_>>>()?;
        let mut child = Command::new(&command.program)
            .args(&arguments)
            .current_dir(self.repository.root.join(&command.folder))
            .envs(self.options.variables.file_variables())
            .envs(token.into_iter().flat_map(|token| {
                registry
                    .token_variables()
                    .iter()
                    .map(move |variable| (variable.as_str(), token))
            }))
            .envs(command.environment.iter().cloned())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {}", command.program))?;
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
            .with_context(|| format!("running {}", command.program))?;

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

    /// The host whose token a real run needs: the resolved one, or offline the one `[repository] host` names.
    fn find_token_host(&self) -> Option<&Host> {
        match &self.host {
            Some((host, _)) => Some(host),
            None => self
                .repository
                .settings
                .host
                .as_deref()
                .and_then(|name| self.repository.reman.find_host(name))
                .map(|host| &**host),
        }
    }

    fn describe_host_repository(&self) -> String {
        match &self.host {
            Some((_, repository)) => repository.clone(),
            None if self.options.offline => {
                "the host (its repository isn't resolved offline)".to_owned()
            }
            None => "no host".to_owned(),
        }
    }

    /// The state of each app's tag and release on the host, in one call; empty offline.
    fn read_release_states(&self, apps: &[AppRelease]) -> Result<BTreeMap<String, ReleaseState>> {
        let Some(host_repository) = &self.host_repository else {
            return Ok(BTreeMap::new());
        };
        let tags = apps.iter().map(|app| app.tag.clone()).collect::<Vec<_>>();
        let states = host_repository.read_releases(&tags)?;

        Ok(tags.into_iter().zip(states).collect())
    }

    /// `state` is the host's; `None` offline.
    fn publish_app(
        &self,
        app: &AppRelease,
        commit: &str,
        state: Option<&ReleaseState>,
        log: &mut dyn std::io::Write,
    ) -> Result<Option<Publication>> {
        let node = &self.repository.nodes[app.index];
        let version = self.check_record_version(app.index)?;
        let tag = app.tag.clone();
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

            let (Some(host_repository), Some(state)) = (&self.host_repository, state) else {
                writeln!(
                    log,
                    "tagged at HEAD already: {tag} (its release is not looked up offline)"
                )?;
                self.upload_assets(app, &[], log)?;

                return Ok(Some(Publication {
                    is_new: false,
                    ..publication
                }));
            };

            if state.has_release {
                writeln!(log, "tagged and released at HEAD already: {tag}")?;
                self.upload_assets(app, &state.assets, log)?;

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
                host_repository.create_releases(&[release])?;
            }

            self.upload_assets(app, &state.assets, log)?;

            return Ok(Some(publication));
        }

        if state.is_some_and(|state| state.has_tag) {
            bail!(
                "{} has the tag {tag}, which the checkout lacks: fetch the tags (`git fetch --tags`) and publish again",
                self.host
                    .as_ref()
                    .map_or("the host", |(_, repository)| repository.as_str())
            );
        }

        writeln!(
            log,
            "{log_action}tag {tag} at {} and release \"{title}\" on {}{release_attributes}",
            CommitId::short(commit),
            self.describe_host_repository(),
        )?;

        if !self.options.dry_run {
            let host_repository = self
                .host_repository
                .as_ref()
                .context("publishing needs the host (drop --offline)")?;

            host_repository.create_tags(std::slice::from_ref(&release))?;
            host_repository.create_releases(&[release])?;
        }

        self.upload_assets(app, &[], log)?;

        Ok(Some(publication))
    }

    /// Uploads the assets the release lacks; an asset of the release's name stays, never replaced.
    fn upload_assets(
        &self,
        app: &AppRelease,
        release_assets: &[String],
        log: &mut dyn std::io::Write,
    ) -> Result<()> {
        let mut uploads = Vec::new();

        for (name, path) in &app.assets {
            if release_assets.contains(name) {
                writeln!(log, "the release {} has the asset {name} already", app.tag)?;
            } else {
                writeln!(
                    log,
                    "{}upload the asset {name} ({}) to {}",
                    if self.options.dry_run { "would " } else { "" },
                    path.to_slash(),
                    app.tag
                )?;
                uploads.push((name.clone(), self.repository.root.join(path)));
            }
        }

        if self.options.dry_run || uploads.is_empty() {
            return Ok(());
        }

        self.host_repository
            .as_ref()
            .context("uploading assets needs the host (drop --offline)")?
            .upload_assets(&app.tag, &uploads)
    }
}
