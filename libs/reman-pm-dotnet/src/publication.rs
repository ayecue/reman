use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use reman_es_core::{Command, FileTree, Package, PathExt};
use reman_es_dotnet::MsBuildFile;
use reman_pm_core::{PublishPlan, PublishRequest, PublishStep};

use super::registry::NuGetRegistry;

pub struct DotnetPublication;

impl DotnetPublication {
    /// `Typeport.Core` 1.0.0 packs to `Typeport.Core.1.0.0.nupkg`.
    pub fn name_file(package: &Package) -> Option<String> {
        Some(format!(
            "{}.{}.nupkg",
            package.name,
            package.version.as_deref()?
        ))
    }

    pub fn create_plan(
        request: &PublishRequest<'_>,
        build_folders: &[String],
    ) -> Result<PublishPlan> {
        if request.registry != NuGetRegistry::NAME {
            bail!("nuget.org is the only registry dotnet publishes to");
        }

        let tree = FileTree::new(request.root, build_folders);
        let mut steps = Vec::new();

        for publish in &request.packages {
            let package = publish.package;
            let Some(file_name) = Self::name_file(package) else {
                bail!("{} has no version", package.name);
            };
            let mut commands = Vec::new();
            let nupkg = match &publish.file {
                Some(file) => file.clone(),
                None => {
                    let project = Self::find_packable_project(&tree, package)?;
                    let relative = project
                        .strip_prefix(&package.path)
                        .unwrap_or(&project)
                        .to_slash();

                    commands.push(
                        Command::new("dotnet", package.path.clone())
                            .arguments(["pack", relative.as_str(), "-c", "Release", "-o"])
                            .argument(request.output.to_string_lossy()),
                    );

                    request.output.join(&file_name)
                }
            };

            commands.push(
                Command::new("dotnet", PathBuf::new())
                    .arguments(["nuget", "push"])
                    .argument(nupkg.to_string_lossy())
                    .arguments([
                        "--source",
                        NuGetRegistry::SOURCE,
                        "--skip-duplicate",
                        "--api-key",
                    ])
                    .variable(NuGetRegistry::KEY_VARIABLE),
            );
            steps.push(PublishStep {
                packages: vec![package.name.clone()],
                commands,
            });
        }

        Ok(PublishPlan {
            removals: Vec::new(),
            files: Vec::new(),
            steps,
        })
    }

    /// The package ID must match the package name used for the registry lookup.
    fn find_packable_project(tree: &FileTree<'_>, package: &Package) -> Result<PathBuf> {
        let mut packable = Vec::new();

        for project in tree.files(&package.path, MsBuildFile::is_project) {
            let text = MsBuildFile::read(tree.root(), &project)?;
            let file = MsBuildFile::parse(&text, &project)?;
            let inside = project.strip_prefix(&package.path).unwrap_or(&project);
            let is_test = inside
                .components()
                .chain(package.path.components().next_back())
                .any(|component| component.as_os_str() == "tests")
                || file
                    .element_values("IsTestProject")
                    .any(|value| value.eq_ignore_ascii_case("true"));
            let is_unpackable = file
                .element_values("IsPackable")
                .any(|value| value.eq_ignore_ascii_case("false"));

            if !is_test && !is_unpackable {
                packable.push((Self::read_package_id(&file, &project), project));
            }
        }

        match packable.as_slice() {
            [(id, project)] if *id == package.name => Ok(project.clone()),
            [(id, project)] => bail!(
                "{}: {} packs the NuGet package {id}, but the package is named {}",
                package.name,
                project.to_slash(),
                package.name
            ),
            [] => bail!("{} has no packable project", package.name),
            _ => bail!(
                "{} has {} packable projects ({}); reman publishes one NuGet package per package",
                package.name,
                packable.len(),
                packable
                    .iter()
                    .map(|(_, project)| project.to_slash())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    fn read_package_id(file: &MsBuildFile<'_>, project: &Path) -> String {
        file.element_values("PackageId")
            .chain(file.element_values("AssemblyName"))
            .next()
            .map(str::to_owned)
            .or_else(|| {
                project
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
            .unwrap_or_default()
    }
}
