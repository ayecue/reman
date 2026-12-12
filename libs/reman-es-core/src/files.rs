use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct FileTree<'a> {
    root: &'a Path,
    build_folders: &'a [String],
}

impl<'a> FileTree<'a> {
    pub fn new(root: &'a Path, build_folders: &'a [String]) -> Self {
        FileTree {
            root,
            build_folders,
        }
    }

    pub fn root(&self) -> &'a Path {
        self.root
    }

    pub fn build_folders(&self) -> &'a [String] {
        self.build_folders
    }

    pub fn files(&self, folder: &Path, matches: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
        let build_folders = self.build_folders.to_vec();
        let walker = ignore::WalkBuilder::new(self.root.join(folder))
            .hidden(false)
            .filter_entry(move |entry| {
                let name = entry.file_name().to_string_lossy();

                name != ".git" && !build_folders.iter().any(|folder| *folder == name)
            })
            .build();
        let mut files = walker
            .flatten()
            .filter(|entry| {
                entry.file_type().is_some_and(|kind| kind.is_file()) && matches(entry.path())
            })
            .filter_map(|entry| Some(entry.path().strip_prefix(self.root).ok()?.to_path_buf()))
            .collect::<Vec<_>>();

        files.sort();

        files
    }

    pub fn is_build_output(&self, path: &Path) -> bool {
        path.components().any(|component| {
            self.build_folders
                .iter()
                .any(|folder| *folder == component.as_os_str().to_string_lossy())
        })
    }
}
