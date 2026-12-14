use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Result, bail};
use regex::Regex;
use reman_es_core::{Dependency, PathExt, Reference, Scope, Target};

use super::msbuild::MsBuildFile;

const IMPORT_DEPTH: usize = 8;

#[derive(Default)]
pub struct FolderPropertyResolver {
    property_folders: BTreeMap<String, PathBuf>,
}

impl FolderPropertyResolver {
    pub fn from_directory(root: &Path, directory: &Path) -> Result<Self> {
        let mut resolver = FolderPropertyResolver::default();

        if let Some(props) = MsBuildFile::find_nearest_props(root, directory) {
            resolver.read(root, &props, 0)?;
        }

        Ok(resolver)
    }

    pub fn find_references(
        &self,
        file: &MsBuildFile<'_>,
        scope: Scope,
        source: &Path,
    ) -> Vec<Reference> {
        static PROPERTY: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\$\((\w+)\)([^';*]*)").unwrap());

        file.expressions()
            .flat_map(|expression| PROPERTY.captures_iter(expression))
            .filter_map(|captures| {
                let folder = self.property_folders.get(&captures[1])?;
                let tail = captures[2].replace('\\', "/");
                let path = folder.join(tail.trim_start_matches('/')).normalize();
                let path = if MsBuildFile::is_project(&path) {
                    path.parent().unwrap_or(Path::new("")).to_path_buf()
                } else {
                    path
                };

                Some(Reference {
                    path,
                    scope,
                    source: source.to_owned(),
                })
            })
            .collect()
    }

    /// For example, `$(Typeport)libs/core/Core.csproj`.
    pub fn find_project_references(&self, file: &MsBuildFile<'_>, scope: Scope) -> Vec<Dependency> {
        static PROJECT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^\$\((\w+)\)([^$';*]+)$").unwrap());

        file.element_attributes("ProjectReference", "Include")
            .filter_map(|include| {
                let captures = PROJECT.captures(include)?;
                let folder = self.property_folders.get(&captures[1])?;
                let path = folder
                    .join(captures[2].replace('\\', "/").trim_start_matches('/'))
                    .normalize();

                Some(Dependency {
                    target: Target::Path(path.parent().unwrap_or(Path::new("")).to_path_buf()),
                    scope,
                })
            })
            .collect()
    }

    fn read(&mut self, root: &Path, props: &Path, depth: usize) -> Result<()> {
        static FULL_PATH: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^\$\(\[System\.IO\.Path\]::GetFullPath\('\$\(MSBuildThisFileDirectory\)([^']*)'\)\)$").unwrap()
        });

        if depth > IMPORT_DEPTH {
            bail!("{}: imports nest past the depth limit", props.to_slash());
        }

        let text = MsBuildFile::read(root, props)?;
        let file = MsBuildFile::parse(&text, props)?;
        let directory = props.parent().unwrap_or(Path::new(""));

        for project in file.element_attributes("Import", "Project") {
            let import = if project.contains("GetPathOfFileAbove") {
                directory
                    .parent()
                    .and_then(|parent| MsBuildFile::find_nearest_props(root, parent))
            } else if !project.contains("$(") {
                Some(directory.join(project.replace('\\', "/")).normalize())
            } else {
                None
            };

            if let Some(import) = import.filter(|import| root.join(import).exists()) {
                self.read(root, &import, depth + 1)?;
            }
        }

        for (name, value) in file.property_values() {
            if let Some(captures) = FULL_PATH.captures(value) {
                self.property_folders
                    .insert(name.to_owned(), directory.join(&captures[1]).normalize());
            }
        }

        Ok(())
    }
}
