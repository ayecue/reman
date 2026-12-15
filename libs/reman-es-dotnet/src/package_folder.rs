use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{FileTree, Package, PathExt, Scope};

use super::folder_property_resolver::FolderPropertyResolver;
use super::import_chain::ImportChain;
use super::ms_build_file::MsBuildFile;

const PROGRAM_OUTPUTS: [&str; 2] = ["Exe", "WinExe"];

pub struct PackageFolder {
    pub path: PathBuf,
    projects: Vec<PathBuf>,
}

struct PackageVersion {
    version: Option<String>,
    version_group: Option<String>,
}

impl PackageFolder {
    pub fn new(path: PathBuf, projects: Vec<PathBuf>) -> Self {
        PackageFolder { path, projects }
    }

    pub fn into_package(self, tree: &FileTree<'_>) -> Result<Package> {
        let root = tree.root();
        let mut dependencies = Vec::new();
        let mut references = Vec::new();
        let mut binary = false;
        let mut is_private = true;

        for project in &self.projects {
            let text = MsBuildFile::read(root, project)?;
            let file = MsBuildFile::parse(&text, project)?;
            let directory = project.parent().unwrap_or(Path::new(""));
            let scope = self.resolve_scope(project, &file);

            is_private &= scope == Scope::Dev
                || file
                    .element_values("IsPackable")
                    .any(|value| value.eq_ignore_ascii_case("false"));
            binary |= file
                .element_values("OutputType")
                .any(|value| PROGRAM_OUTPUTS.contains(&value));

            let property_resolver = FolderPropertyResolver::from_directory(root, directory)?;

            dependencies.extend(file.find_project_references(directory, scope));
            dependencies.extend(property_resolver.find_project_references(&file, scope));
            references.extend(property_resolver.find_references(&file, scope, project));
            references.extend(
                ImportChain::read_directory_files(root, directory)?.into_references(scope, project),
            );
        }

        let version = Self::read_version(tree, &self.path)?;

        Ok(Package {
            name: self.name(root)?,
            version: version.version,
            version_group: version.version_group,
            dependencies,
            references,
            is_private,
            binary,
            library: true,
            path: self.path,
        })
    }

    /// Only the folder's own files are used when it has a project; folders below such a package may be packages of
    /// their own.
    pub fn find_version_files(tree: &FileTree<'_>, folder: &Path) -> Vec<PathBuf> {
        let version_files = tree.files(folder, |path| {
            MsBuildFile::is_project(path)
                || path
                    .file_name()
                    .is_some_and(|name| name == MsBuildFile::DIRECTORY_PROPS)
        });
        let is_in_folder = |file: &PathBuf| file.parent() == Some(folder);

        if version_files
            .iter()
            .any(|file| is_in_folder(file) && MsBuildFile::is_project(file))
        {
            version_files.into_iter().filter(is_in_folder).collect()
        } else {
            version_files
        }
    }

    /// The nearest `Directory.Build.props` above the folder supplies a version shared by the packages below it.
    fn read_version(tree: &FileTree<'_>, folder: &Path) -> Result<PackageVersion> {
        for file in Self::find_version_files(tree, folder) {
            if let Some(version) = Self::read_version_value(tree.root(), &file)? {
                return Ok(PackageVersion {
                    version: Some(version),
                    version_group: None,
                });
            }
        }

        for ancestor in folder.ancestors().skip(1) {
            let props = ancestor.join(MsBuildFile::DIRECTORY_PROPS);

            if !tree.root().join(&props).is_file() {
                continue;
            }

            if let Some(version) = Self::read_version_value(tree.root(), &props)? {
                return Ok(PackageVersion {
                    version: Some(version),
                    version_group: Some(Self::name_version_group(&props)),
                });
            }
        }

        Ok(PackageVersion {
            version: None,
            version_group: None,
        })
    }

    pub fn name_version_group(props: &Path) -> String {
        format!("{} <Version>", props.to_slash())
    }

    pub fn find_version_group_file(version_group: &str) -> Option<PathBuf> {
        version_group.strip_suffix(" <Version>").map(PathBuf::from)
    }

    fn read_version_value(root: &Path, file: &Path) -> Result<Option<String>> {
        let text = MsBuildFile::read(root, file)?;

        Ok(MsBuildFile::parse(&text, file)?
            .element_values("Version")
            .next()
            .map(str::to_owned))
    }

    fn resolve_scope(&self, project: &Path, file: &MsBuildFile<'_>) -> Scope {
        let inside = project.strip_prefix(&self.path).unwrap_or(project);
        let test = inside
            .components()
            .chain(self.path.components().next_back())
            .any(|component| component.as_os_str() == "tests")
            || file
                .element_values("IsTestProject")
                .any(|value| value.eq_ignore_ascii_case("true"));

        if test { Scope::Dev } else { Scope::Normal }
    }

    fn name(&self, root: &Path) -> Result<String> {
        let mut solutions = Vec::new();

        for entry in std::fs::read_dir(root.join(&self.path))? {
            let path = PathBuf::from(entry?.file_name());

            if path
                .extension()
                .is_some_and(|extension| extension == "slnx" || extension == "sln")
            {
                solutions.push(path);
            }
        }

        let stem = |path: &Path| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        };
        let name = match (solutions.as_slice(), self.projects.as_slice()) {
            ([solution], _) => stem(solution),
            (_, [project]) => stem(project),
            _ => self
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
        };

        name.with_context(|| format!("{} has no name", self.path.to_slash()))
    }
}
