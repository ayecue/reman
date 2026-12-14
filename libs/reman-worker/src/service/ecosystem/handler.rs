use anyhow::{Context, anyhow};
use duplex_driver_process::ResponseWriter;
use reman_es_core::{Ecosystem, PackageDiscovery, SlashPath};
use reman_protocol_provider::ecosystem_provider::{
    CheckOptions, CheckOptionsResponse, CreateLockCommand, CreateLockCommandResponse,
    CreateVersionFiles, CreateVersionFilesResponse, Failure, FindWorkspaces, PackageVersionState,
    ReadPackages, ReadVersionStates, WorkspacePackages, WorkspacePath, WriteVersions,
    WriteVersionsResponse,
};
use reman_schema::reman::{Command, FileWrite, VersionState};

use super::super::discovery::DiscoveryCall;
use super::super::overlay_editor::OverlayEditor;
use super::super::session::SessionFolder;
use super::super::set::ServiceSet;

pub(super) struct EcosystemHandler {
    pub(super) ecosystems: ServiceSet<dyn Ecosystem>,
    pub(super) root: SessionFolder,
}

type Outcome<T> = Result<T, Failure>;

impl EcosystemHandler {
    pub(super) fn find_discovery(&self, name: &str) -> Outcome<&dyn PackageDiscovery> {
        Ok(self
            .ecosystems
            .find(name)?
            .discovery()
            .ok_or_else(|| anyhow!("{name} finds no packages of its own"))?)
    }

    pub(super) fn parse_options(text: &str) -> Outcome<toml::Table> {
        Ok(toml::from_str(text).context("the options aren't TOML")?)
    }

    pub(super) fn check_options(
        &self,
        message: &CheckOptions<'_>,
    ) -> Outcome<CheckOptionsResponse> {
        let options = Self::parse_options(&message.options.text)?;

        Ok(CheckOptionsResponse {
            problem: self
                .ecosystems
                .find(&message.ecosystem)?
                .check_options(&options)
                .err()
                .map(|error| format!("{error:#}")),
        })
    }

    pub(super) fn find_workspaces(
        &self,
        message: &FindWorkspaces<'_>,
        writer: &ResponseWriter<WorkspacePath>,
    ) -> Outcome<()> {
        let root = self.root.read()?;
        let call = DiscoveryCall {
            discovery: self.find_discovery(&message.ecosystem)?,
            root,
            build_folders: &message.build_folders,
        };

        for path in call.find_workspaces(&message.files)? {
            writer.send(WorkspacePath { path })?;
        }

        Ok(())
    }

    pub(super) fn read_packages(
        &self,
        message: &ReadPackages<'_>,
        writer: &ResponseWriter<WorkspacePackages>,
    ) -> Outcome<()> {
        let root = self.root.read()?;
        let call = DiscoveryCall {
            discovery: self.find_discovery(&message.ecosystem)?,
            root,
            build_folders: &message.build_folders,
        };

        for workspace in message.workspaces.iter() {
            writer.send(WorkspacePackages {
                workspace: call.read_workspace(workspace)?,
            })?;
        }

        Ok(())
    }

    pub(super) fn read_version_states(
        &self,
        message: ReadVersionStates<'_>,
        writer: &ResponseWriter<PackageVersionState>,
    ) -> Outcome<()> {
        let root = self.root.read()?;
        let scheme = self.ecosystems.find(&message.ecosystem)?.version_scheme();

        for package in message.packages.into_owned() {
            let package = package.into_package();
            let state = scheme
                .has_open_version(root, &package)
                .and_then(|open| {
                    Ok(VersionState {
                        open,
                        imports: scheme.read_imports(root, &package)?,
                    })
                })
                .with_context(|| format!("reading the history of {}", package.name))?;

            writer.send(PackageVersionState { state })?;
        }

        Ok(())
    }

    pub(super) fn write_versions(
        &self,
        message: WriteVersions<'_>,
    ) -> Outcome<WriteVersionsResponse> {
        let root = self.root.read()?;
        let ecosystem = self.ecosystems.find(&message.ecosystem)?;
        let writes = OverlayEditor::new(root, &message.build_folders, &message.overlay)
            .write_changes(message.changes.into_owned(), |changes, editor| {
                ecosystem.version_scheme().write_versions(changes, editor)
            })?;

        Ok(WriteVersionsResponse { writes })
    }

    pub(super) fn create_lock_command(
        &self,
        message: &CreateLockCommand<'_>,
    ) -> Outcome<CreateLockCommandResponse> {
        let options = Self::parse_options(&message.options.text)?;
        let folders = message
            .folders
            .iter()
            .map(|folder| folder.to_native_path())
            .collect::<Vec<_>>();
        let command = self
            .ecosystems
            .find(&message.ecosystem)?
            .version_scheme()
            .lock_command(&options, &folders)?;

        Ok(CreateLockCommandResponse {
            command: Command::from_command(command),
        })
    }

    pub(super) fn create_version_files(
        &self,
        message: CreateVersionFiles<'_>,
    ) -> Outcome<CreateVersionFilesResponse> {
        let root = self.root.read()?;
        let scheme = self.ecosystems.find(&message.ecosystem)?.version_scheme();
        let mut files = Vec::new();

        for package in message.packages.into_owned() {
            let file = scheme.version_file(root, &package.into_package())?;

            files.push(file.map(FileWrite::from_write));
        }

        Ok(CreateVersionFilesResponse { files })
    }
}
