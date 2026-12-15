use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, bail};
use regex::Regex;
use reman_es_core::PathExt;
use roxmltree::Document;

use super::ms_build_file::MsBuildFile;

pub struct Solution {
    pub path: PathBuf,
}

impl Solution {
    pub fn find(root: &Path, folder: &Path) -> Result<Option<Self>> {
        let mut solutions = Vec::new();

        for entry in std::fs::read_dir(root.join(folder))
            .with_context(|| format!("reading {}", folder.to_slash()))?
        {
            let path = folder.join(entry?.file_name());

            if path
                .extension()
                .is_some_and(|extension| extension == "slnx" || extension == "sln")
            {
                solutions.push(path);
            }
        }

        solutions.sort();

        match solutions.as_slice() {
            [] => Ok(None),
            [path] => Ok(Some(Solution { path: path.clone() })),
            _ => bail!(
                "{} has several solutions ({}): keep one",
                folder.to_slash(),
                solutions
                    .iter()
                    .map(|path| path.to_slash())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    pub fn read_project_paths(&self, root: &Path) -> Result<Vec<PathBuf>> {
        static SLN_PROJECT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"(?m)^Project\("\{[^}]+\}"\)\s*=\s*"[^"]*",\s*"([^"]+)""#).unwrap()
        });

        let text = std::fs::read_to_string(root.join(&self.path))
            .with_context(|| format!("reading {}", self.path.to_slash()))?;
        let folder = self.path.parent().unwrap_or(Path::new(""));
        let paths = if self
            .path
            .extension()
            .is_some_and(|extension| extension == "slnx")
        {
            Document::parse(&text)
                .with_context(|| format!("parsing {}", self.path.to_slash()))?
                .descendants()
                .filter(|node| node.has_tag_name("Project"))
                .filter_map(|node| node.attribute("Path").map(str::to_owned))
                .collect::<Vec<_>>()
        } else {
            SLN_PROJECT
                .captures_iter(&text)
                .map(|captures| captures[1].to_owned())
                .collect()
        };

        Ok(paths
            .into_iter()
            .map(|path| folder.join(path.replace('\\', "/")).normalize())
            .filter(|path| MsBuildFile::is_project(path))
            .collect())
    }
}
