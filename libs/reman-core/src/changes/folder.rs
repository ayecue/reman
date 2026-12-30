use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use indexmap::IndexMap;
use jiff::civil::Date;
use reman_es_core::PathExt;

use super::{ChangeFile, Level, ReleaseRecord};
use crate::checkout::Checkout;
use crate::edits::FileEditSet;
use crate::repository::Repository;

const DEFAULT_NAME: &str = "change";
const NAME_WORDS: usize = 6;
const NEXT_RELEASE_FOLDER: &str = "pending";

pub struct ChangeFolder<'a> {
    repository: &'a Repository,
    path: PathBuf,
}

impl<'a> ChangeFolder<'a> {
    pub fn new(repository: &'a Repository, path: PathBuf) -> Self {
        ChangeFolder { repository, path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn next_release_path(&self) -> PathBuf {
        self.path.join(NEXT_RELEASE_FOLDER)
    }

    pub fn release_path(&self, date: Date) -> PathBuf {
        let exists = |name: &str| self.repository.root.join(&self.path).join(name).exists();
        let mut name = date.to_string();
        let mut counter = 2;

        while exists(&name) {
            name = format!("{date}-{counter}");
            counter += 1;
        }

        self.path.join(name)
    }

    pub fn record_path(&self) -> PathBuf {
        self.path.join(ReleaseRecord::FILE_NAME)
    }

    pub fn record(&self) -> Result<Option<ReleaseRecord>> {
        ReleaseRecord::read(&self.repository.root.join(self.record_path()))
    }

    pub fn files(&self) -> Result<Vec<ChangeFile>> {
        if let Some(loose) = Self::read_change_files(&self.repository.root, &self.path)?.first() {
            bail!(
                "{} is not in {}: pending change files go there",
                loose.to_slash(),
                self.next_release_path().to_slash()
            );
        }

        let mut files = Vec::new();

        for path in Self::read_change_files(&self.repository.root, &self.next_release_path())? {
            let text = std::fs::read_to_string(self.repository.root.join(&path))
                .with_context(|| format!("reading {}", path.to_slash()))?;

            let file = ChangeFile::parse(&path, &text)?;

            file.check_title()?;
            files.push(file);
        }

        files.sort_by(|a, b| a.path.cmp(&b.path));

        Ok(files)
    }

    pub fn release_files_since(&self, git: &Checkout, base: &str) -> Result<Vec<ChangeFile>> {
        let mut candidates = Vec::new();

        for path in git.diff_paths(base)? {
            let Ok(inside) = path.strip_prefix(&self.path) else {
                continue;
            };
            let components = inside
                .components()
                .map(|component| component.as_os_str().to_string_lossy())
                .collect::<Vec<_>>();
            let [folder, name] = components.as_slice() else {
                continue;
            };

            if folder != NEXT_RELEASE_FOLDER
                && name.ends_with(".md")
                && !name.eq_ignore_ascii_case("README.md")
            {
                candidates.push(path);
            }
        }

        let mut files = Vec::new();

        for (path, before) in candidates.iter().zip(git.read_files(base, &candidates)?) {
            if before.is_some() {
                continue;
            }

            let Ok(text) = std::fs::read_to_string(self.repository.root.join(path)) else {
                continue;
            };

            files.push(ChangeFile::parse(path, &text)?);
        }

        files.sort_by(|a, b| a.path.cmp(&b.path));

        Ok(files)
    }

    pub fn create(&self, project_levels: &[String], note: &str) -> Result<FileEditSet> {
        let mut levels = IndexMap::new();

        for project_level in project_levels {
            let Some((name, level)) = project_level.rsplit_once(':') else {
                bail!("`{project_level}` is not `project:level`");
            };
            let node = self.repository.resolve(name)?;

            levels.insert(self.repository.nodes[node].id.clone(), Level::parse(level)?);
        }

        let path = self.next_release_path().join(self.file_name(note));
        let text = ChangeFile::render(&levels, note)?;
        let mut edits = FileEditSet::new(self.repository.tree());

        ChangeFile::parse(&path, &text)?.check_title()?;
        edits.write(&path, text);

        Ok(edits)
    }

    pub fn file_name(&self, note: &str) -> String {
        let slug = slug::slugify(
            note.split_whitespace()
                .take(NAME_WORDS)
                .collect::<Vec<_>>()
                .join(" "),
        );
        let slug = if slug.is_empty() {
            DEFAULT_NAME.to_owned()
        } else {
            slug
        };
        let exists = |name: &str| {
            self.repository
                .root
                .join(self.next_release_path())
                .join(name)
                .exists()
        };
        let mut name = format!("{slug}.md");
        let mut counter = 2;

        while exists(&name) {
            name = format!("{slug}-{counter}.md");
            counter += 1;
        }

        name
    }

    fn read_change_files(root: &Path, folder: &Path) -> Result<Vec<PathBuf>> {
        let Ok(directory_entries) = std::fs::read_dir(root.join(folder)) else {
            return Ok(Vec::new());
        };
        let mut paths = Vec::new();

        for directory_entry in directory_entries {
            let directory_entry = directory_entry?;
            let name = directory_entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };

            if directory_entry.file_type()?.is_file()
                && name.ends_with(".md")
                && !name.eq_ignore_ascii_case("README.md")
            {
                paths.push(folder.join(name));
            }
        }

        Ok(paths)
    }
}
