use std::path::{Path, PathBuf};

use anyhow::Result;
use reman_es_core::{Command, DefaultTaskTable, FileTree, Package, PackageDiscovery};
use reman_http::{AuthorizedClient, HttpClient};
use reman_pm_cargo::Cargo;
use reman_pm_core::{
    PackageManager, PublishAuthentication, PublishPlan, PublishRequest, PublishStep, Registry,
    UploadFailure,
};
use reman_worker::Worker;
use tempfile::TempDir;

#[derive(Clone)]
pub struct UploadScript {
    folder: PathBuf,
    helper_test: String,
}

struct ScriptPackageManager {
    script: UploadScript,
}

struct ScriptRegistry {
    script: UploadScript,
}

impl UploadScript {
    const CONFIGURATION: &str = "script.conf";
    const CONFIGURATION_VARIABLE: &str = "REMAN_SCRIPT_CONFIGURATION";
    const FOLDER_VARIABLE: &str = "REMAN_SCRIPT_FOLDER";
    pub const IDENTITY_VARIABLE: &str = "REMAN_SCRIPT_IDENTITY";
    pub const NAME: &str = "script";
    const PACKAGE_VARIABLE: &str = "REMAN_SCRIPT_PACKAGE";
    const SOURCE_VARIABLE: &str = "REMAN_SCRIPT_SOURCE";
    pub const TOKEN_VARIABLE: &str = "REMAN_SCRIPT_TOKEN";

    /// The directory must exist for every reman run.
    pub fn new(folder: &TempDir, helper_test: &str) -> Self {
        UploadScript {
            folder: folder.path().to_owned(),
            helper_test: helper_test.to_owned(),
        }
    }

    pub fn create_worker(&self) -> Worker {
        Worker::new()
            .package_manager(ScriptPackageManager {
                script: self.clone(),
            })
            .registry(ScriptRegistry {
                script: self.clone(),
            })
    }

    /// `packed` marks a package built from sources.
    pub fn read_upload(&self, package: &str) -> Option<String> {
        std::fs::read_to_string(self.folder.join(package)).ok()
    }

    pub fn read_environment(&self, package: &str) -> Option<String> {
        std::fs::read_to_string(self.folder.join(format!("{package}.environment"))).ok()
    }

    pub fn fail_once(&self, package: &str, output: &str, is_uploaded: bool) {
        std::fs::write(
            self.folder.join(format!("{package}.failure")),
            format!("{is_uploaded}\n{output}"),
        )
        .unwrap();
    }

    pub fn run_helper() {
        let Some(folder) = std::env::var_os(Self::FOLDER_VARIABLE).map(PathBuf::from) else {
            return;
        };
        let package = std::env::var(Self::PACKAGE_VARIABLE).unwrap();
        let failure = folder.join(format!("{package}.failure"));
        let upload = || match std::env::var_os(Self::SOURCE_VARIABLE) {
            Some(source) => std::fs::copy(source, folder.join(&package)).map(|_| ()),
            None => std::fs::write(folder.join(&package), "packed"),
        };

        std::fs::write(
            folder.join(format!("{package}.environment")),
            format!(
                "token={}\nconfiguration={}",
                std::env::var(Self::TOKEN_VARIABLE).unwrap_or_default(),
                std::fs::read_to_string(std::env::var(Self::CONFIGURATION_VARIABLE).unwrap())
                    .unwrap()
            ),
        )
        .unwrap();

        if let Ok(text) = std::fs::read_to_string(&failure) {
            let (is_uploaded, output) = text.split_once('\n').unwrap();

            std::fs::remove_file(&failure).unwrap();

            if is_uploaded == "true" {
                upload().unwrap();
            }

            eprintln!("{output}");
            std::process::exit(1);
        }

        upload().unwrap();
    }

    fn create_command(&self, package: &str, source: Option<&Path>, output: &Path) -> Command {
        let mut command = Command::new(
            &std::env::current_exe().unwrap().to_string_lossy(),
            PathBuf::new(),
        )
        .arguments([
            self.helper_test.as_str(),
            "--exact",
            "--ignored",
            "--nocapture",
            "--quiet",
        ])
        .environment(Self::FOLDER_VARIABLE, &self.folder.to_string_lossy())
        .environment(Self::PACKAGE_VARIABLE, package)
        .environment(
            Self::CONFIGURATION_VARIABLE,
            &output.join(Self::CONFIGURATION).to_string_lossy(),
        );

        if let Some(source) = source {
            command = command.environment(Self::SOURCE_VARIABLE, &source.to_string_lossy());
        }

        command
    }
}

impl ScriptPackageManager {
    fn describe_authentication(authentication: Option<PublishAuthentication>) -> String {
        let Some(authentication) = authentication else {
            return "undecided".to_owned();
        };

        match (authentication.uses_token, authentication.uses_identity) {
            (true, false) => format!("token from ${}", UploadScript::TOKEN_VARIABLE),
            (true, true) => format!(
                "token from ${}, provenance from the identity",
                UploadScript::TOKEN_VARIABLE
            ),
            (false, true) => "the identity".to_owned(),
            (false, false) => "nothing".to_owned(),
        }
    }
}

impl PackageManager for ScriptPackageManager {
    fn name(&self) -> &str {
        UploadScript::NAME
    }

    fn ecosystem(&self) -> &str {
        "rust"
    }

    fn build_folders(&self) -> Vec<String> {
        Cargo.build_folders()
    }

    fn detect(&self, _root: &Path, _workspace: &Path) -> Result<bool> {
        Ok(false)
    }

    fn registry(&self) -> Option<&str> {
        Some(UploadScript::NAME)
    }

    fn publish_plan(&self, request: &PublishRequest<'_>) -> Result<PublishPlan> {
        let steps = request
            .packages
            .iter()
            .map(|publish| {
                let package = format!(
                    "{}-{}",
                    publish.package.name,
                    publish.package.version.as_deref().unwrap_or_default()
                );

                PublishStep {
                    packages: vec![publish.package.name.clone()],
                    commands: vec![self.script.create_command(
                        &package,
                        publish.file.as_deref(),
                        request.output,
                    )],
                }
            })
            .collect();

        Ok(PublishPlan {
            removals: Vec::new(),
            files: vec![(
                request.output.join(UploadScript::CONFIGURATION),
                Self::describe_authentication(request.authentication),
            )],
            steps,
        })
    }

    fn package_file_name(&self, package: &Package) -> Option<String> {
        Some(format!(
            "{}-{}.script",
            package.name,
            package.version.as_deref()?
        ))
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        Ok(DefaultTaskTable::default())
    }
}

impl PackageDiscovery for ScriptPackageManager {
    fn find_workspaces(&self, tree: &FileTree<'_>, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        Cargo.find_workspaces(tree, files)
    }

    fn packages(&self, tree: &FileTree<'_>, workspace: &Path) -> Result<Vec<Package>> {
        Cargo.packages(tree, workspace)
    }
}

impl Registry for ScriptRegistry {
    fn name(&self) -> &str {
        UploadScript::NAME
    }

    fn token_variables(&self) -> &[&str] {
        &[UploadScript::TOKEN_VARIABLE]
    }

    fn token_origins(&self) -> Vec<String> {
        Vec::new()
    }

    fn authorization(&self) -> &str {
        "{token}"
    }

    fn identity_variables(&self) -> &[&str] {
        &[UploadScript::IDENTITY_VARIABLE]
    }

    fn has_version(
        &self,
        _http: &HttpClient,
        _client: &dyn AuthorizedClient,
        name: &str,
        version: &str,
    ) -> Result<bool> {
        Ok(self
            .script
            .folder
            .join(format!("{name}-{version}"))
            .is_file())
    }

    fn classify_failure(&self, output: &str) -> UploadFailure {
        if output.contains("duplicate") {
            UploadFailure::Duplicate
        } else {
            UploadFailure::Other
        }
    }
}
