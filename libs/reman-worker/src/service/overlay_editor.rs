use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{FileEditor, FileTree, PathExt, VersionChange};
use reman_schema::VersionChangeRecord;
use reman_schema::reman::{FileWrite, VersionChange as VersionChangeMessage};

/// Reads reman's overlay and earlier writes before disk.
pub struct OverlayEditor<'a> {
    root: &'a Path,
    build_folders: &'a [String],
    overlay: BTreeMap<PathBuf, String>,
    writes: Vec<(PathBuf, String)>,
}

impl<'a> OverlayEditor<'a> {
    pub fn new(root: &'a Path, build_folders: &'a [String], overlay: &[FileWrite]) -> Self {
        OverlayEditor {
            root,
            build_folders,
            overlay: overlay
                .iter()
                .map(|write| write.clone().into_write())
                .collect(),
            writes: Vec::new(),
        }
    }

    pub fn write_changes(
        mut self,
        changes: Vec<VersionChangeMessage>,
        write: impl FnOnce(&[VersionChange<'_>], &mut Self) -> Result<()>,
    ) -> Result<Vec<FileWrite>> {
        let records = changes
            .into_iter()
            .map(VersionChangeMessage::into_record)
            .collect::<Vec<_>>();
        let changes = records
            .iter()
            .map(VersionChangeRecord::as_change)
            .collect::<Vec<_>>();

        write(&changes, &mut self)?;

        Ok(self.writes.into_iter().map(FileWrite::from_write).collect())
    }
}

impl FileEditor for OverlayEditor<'_> {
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
