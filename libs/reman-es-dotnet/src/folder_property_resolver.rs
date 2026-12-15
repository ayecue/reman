use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::Result;
use regex::Regex;
use reman_es_core::{Dependency, PathExt, Reference, Scope, Target};

use super::import_chain::ImportChain;
use super::ms_build_file::MsBuildFile;

#[derive(Default)]
pub struct FolderPropertyResolver {
    property_folders: BTreeMap<String, PathBuf>,
}

impl FolderPropertyResolver {
    pub fn from_directory(root: &Path, directory: &Path) -> Result<Self> {
        let mut resolver = FolderPropertyResolver::default();

        if let Some(props) =
            MsBuildFile::find_nearest(root, directory, MsBuildFile::DIRECTORY_PROPS)
        {
            for file in ImportChain::read(root, &props)?.files() {
                resolver.read(root, file)?;
            }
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

    fn read(&mut self, root: &Path, props: &Path) -> Result<()> {
        static FULL_PATH: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^\$\(\[System\.IO\.Path\]::GetFullPath\('\$\(MSBuildThisFileDirectory\)([^']*)'\)\)$").unwrap()
        });

        let text = MsBuildFile::read(root, props)?;
        let file = MsBuildFile::parse(&text, props)?;
        let directory = props.parent().unwrap_or(Path::new(""));

        for (name, value) in file.property_values() {
            if let Some(captures) = FULL_PATH.captures(value) {
                self.property_folders
                    .insert(name.to_owned(), directory.join(&captures[1]).normalize());
            }
        }

        Ok(())
    }
}
