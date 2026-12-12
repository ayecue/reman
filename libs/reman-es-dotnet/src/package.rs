use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{FileTree, Package, PathExt, Scope};

use super::msbuild::MsBuildFile;
use super::properties::FolderPropertyTable;

const PROGRAM_OUTPUTS: [&str; 2] = ["Exe", "WinExe"];

pub struct PackageFolder {
    pub path: PathBuf,
    projects: Vec<PathBuf>,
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
            let scope = self.scope_of(project, &file);

            is_private &= scope == Scope::Dev
                || file
                    .values("IsPackable")
                    .any(|value| value.eq_ignore_ascii_case("false"));
            binary |= file
                .values("OutputType")
                .any(|value| PROGRAM_OUTPUTS.contains(&value));
            dependencies.extend(file.project_references(directory, scope));
            references.extend(
                FolderPropertyTable::from_directory(root, directory)?
                    .references(&file, scope, project),
            );
        }

        Ok(Package {
            name: self.name(root)?,
            version: Self::read_version(tree, &self.path)?,
            version_group: None,
            dependencies,
            references,
            is_private,
            binary,
            library: true,
            path: self.path,
        })
    }

    pub fn find_version_files(tree: &FileTree<'_>, folder: &Path) -> Vec<PathBuf> {
        tree.files(folder, |path| {
            MsBuildFile::is_project(path)
                || path
                    .file_name()
                    .is_some_and(|name| name == MsBuildFile::DIRECTORY_PROPS)
        })
    }

    fn read_version(tree: &FileTree<'_>, folder: &Path) -> Result<Option<String>> {
        for file in Self::find_version_files(tree, folder) {
            let text = MsBuildFile::read(tree.root(), &file)?;

            if let Some(version) = MsBuildFile::parse(&text, &file)?.values("Version").next() {
                return Ok(Some(version.to_owned()));
            }
        }

        Ok(None)
    }

    fn scope_of(&self, project: &Path, file: &MsBuildFile<'_>) -> Scope {
        let inside = project.strip_prefix(&self.path).unwrap_or(project);
        let test = inside
            .components()
            .any(|component| component.as_os_str() == "tests")
            || file
                .values("IsTestProject")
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
