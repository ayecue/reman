use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{FileTree, GlobMatcher, Package, PathExt, Target};
use reman_es_typescript::PackageJson;
use serde::Deserialize;

pub struct PnpmWorkspace {
    folder: PathBuf,
    inclusions: GlobMatcher,
    exclusions: GlobMatcher,
    overrides: BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
struct WorkspaceFile {
    #[serde(default)]
    packages: Vec<String>,
    #[serde(default)]
    overrides: BTreeMap<String, String>,
}

impl PnpmWorkspace {
    pub const FILE_NAME: &str = "pnpm-workspace.yaml";

    pub fn read(root: &Path, folder: &Path) -> Result<Self> {
        let path = root.join(folder).join(Self::FILE_NAME);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let file: WorkspaceFile = serde_yaml_ng::from_str(&text)
            .with_context(|| format!("parsing {}", path.display()))?;
        let (exclusions, inclusions): (Vec<&String>, Vec<&String>) = file
            .packages
            .iter()
            .partition(|pattern| pattern.starts_with('!'));

        Ok(PnpmWorkspace {
            folder: folder.to_owned(),
            inclusions: GlobMatcher::new(inclusions)?,
            exclusions: GlobMatcher::new(exclusions.iter().map(|pattern| &pattern[1..]))?,
            overrides: file.overrides,
        })
    }

    pub fn packages(&self, tree: &FileTree<'_>) -> Result<Vec<Package>> {
        let manifests = tree.files(&self.folder, |path| {
            path.file_name()
                .is_some_and(|name| name == PackageJson::FILE_NAME)
        });
        let mut packages = Vec::new();

        for manifest in manifests {
            let folder = manifest.parent().unwrap_or(Path::new("")).to_path_buf();

            if self.contains(&folder)
                && let Some(package) = PackageJson::read(tree.root(), &folder)?
                    .into_package(|name, specifier| self.target_of(name, specifier))
            {
                packages.push(package);
            }
        }

        Ok(packages)
    }

    /// Resolves override links and `workspace:` specifiers.
    fn target_of(&self, name: &str, specifier: &str) -> Option<Target> {
        if let Some(link) = self
            .overrides
            .get(name)
            .and_then(|value| PackageJson::extract_local_path(value))
        {
            Some(Target::Path(self.folder.join(link).normalize()))
        } else if specifier.starts_with("workspace:") {
            Some(Target::Name(name.to_owned()))
        } else {
            None
        }
    }

    fn contains(&self, folder: &Path) -> bool {
        let inside = folder
            .strip_prefix(&self.folder)
            .unwrap_or(folder)
            .to_slash();

        !inside.is_empty() && self.inclusions.matches(&inside) && !self.exclusions.matches(&inside)
    }
}
