use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};

pub trait PathExt {
    fn normalize(&self) -> PathBuf;

    fn to_slash(&self) -> String;

    /// A repository folder in messages: slash-separated, and `.` for the root.
    fn describe_folder(&self) -> String;
}

impl PathExt for Path {
    fn normalize(&self) -> PathBuf {
        let mut normal = PathBuf::new();

        for component in self.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    if !normal.pop() {
                        normal.push("..");
                    }
                }
                other => normal.push(other),
            }
        }

        normal
    }

    fn describe_folder(&self) -> String {
        match self.to_slash() {
            folder if folder.is_empty() => ".".to_owned(),
            folder => folder,
        }
    }

    fn to_slash(&self) -> String {
        let parts = self
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>();

        parts.join("/")
    }
}

pub trait SlashPath {
    fn to_native_path(&self) -> PathBuf;
}

impl SlashPath for str {
    fn to_native_path(&self) -> PathBuf {
        self.split('/').filter(|part| !part.is_empty()).collect()
    }
}

pub struct GlobMatcher {
    patterns: GlobSet,
}

impl GlobMatcher {
    pub fn new(patterns: impl IntoIterator<Item = impl AsRef<str>>) -> Result<Self> {
        let mut builder = GlobSetBuilder::new();

        for pattern in patterns {
            let pattern = pattern.as_ref();

            builder.add(Glob::new(pattern).with_context(|| format!("the glob `{pattern}`"))?);
        }

        Ok(GlobMatcher {
            patterns: builder.build()?,
        })
    }

    pub fn matches(&self, path: impl AsRef<Path>) -> bool {
        self.patterns.is_match(path)
    }
}
