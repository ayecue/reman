use std::path::Path;

use anyhow::Result;

use super::FileTree;

/// Reads return text supplied by earlier writes.
pub trait FileEditor {
    fn tree(&self) -> FileTree<'_>;

    fn read(&self, path: &Path) -> Result<Option<String>>;

    fn write(&mut self, path: &Path, text: String);
}
