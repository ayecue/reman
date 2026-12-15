use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use reman_es_core::{PathExt, Reference, Scope};

use super::ms_build_file::MsBuildFile;

const IMPORT_DEPTH: usize = 8;

/// Files in MSBuild evaluation order: imported files precede the file importing them.
pub struct ImportChain {
    files: Vec<PathBuf>,
}

impl ImportChain {
    pub fn read(root: &Path, file: &Path) -> Result<Self> {
        let mut chain = ImportChain { files: Vec::new() };

        chain.add(root, file, 0)?;

        Ok(chain)
    }

    /// The files MSBuild imports into the projects of a folder without naming them: the nearest
    /// `Directory.Build.props`, `Directory.Build.targets` and `Directory.Packages.props` above it, with their imports.
    pub fn read_directory_files(root: &Path, directory: &Path) -> Result<Self> {
        let mut chain = ImportChain { files: Vec::new() };

        for name in MsBuildFile::DIRECTORY_FILES {
            if let Some(file) = MsBuildFile::find_nearest(root, directory, name) {
                chain.add(root, &file, 0)?;
            }
        }

        Ok(chain)
    }

    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    pub fn into_references(self, scope: Scope, source: &Path) -> impl Iterator<Item = Reference> {
        self.files.into_iter().map(move |path| Reference {
            path,
            scope,
            source: source.to_owned(),
        })
    }

    fn add(&mut self, root: &Path, file: &Path, depth: usize) -> Result<()> {
        if depth > IMPORT_DEPTH {
            bail!("{}: imports nest past the depth limit", file.to_slash());
        }

        let text = MsBuildFile::read(root, file)?;

        for import in MsBuildFile::parse(&text, file)?.find_imports(root, file) {
            self.add(root, &import, depth + 1)?;
        }

        if !self.files.iter().any(|path| path == file) {
            self.files.push(file.to_owned());
        }

        Ok(())
    }
}
