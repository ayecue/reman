use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{FileEditor, FileTree, PathExt};

pub struct WorkerEditor<'a> {
    pub root: &'a Path,
    pub build_folders: &'a [String],
    pub overlay: &'a mut BTreeMap<PathBuf, String>,
    pub writes: Vec<(PathBuf, String)>,
}

impl FileEditor for WorkerEditor<'_> {
    fn tree(&self) -> FileTree<'_> {
        FileTree::new(self.root, self.build_folders)
    }

    fn read(&self, path: &Path) -> Result<Option<String>> {
        if let Some(text) = self.overlay.get(path) {
            return Ok(Some(text.clone()));
        }

        let absolute = self.root.join(path);

        if !absolute.exists() {
            return Ok(None);
        }

        std::fs::read_to_string(&absolute)
            .map(Some)
            .with_context(|| format!("reading {}", path.to_slash()))
    }

    fn write(&mut self, path: &Path, text: String) {
        self.overlay.insert(path.to_owned(), text.clone());
        self.writes.push((path.to_owned(), text));
    }
}
