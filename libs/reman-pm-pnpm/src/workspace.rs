use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{FileTree, GlobMatcher, Package, PathExt, Target};
use reman_es_typescript::PackageJson;
use serde::Deserialize;

pub struct PnpmWorkspace {
    folder: PathBuf,
    /// The patterns of `pnpm-workspace.yaml`; a package without the file is a workspace of its own.
    members: Option<PnpmMemberFilter>,
    overrides: BTreeMap<String, String>,
}

struct PnpmMemberFilter {
    inclusions: GlobMatcher,
    exclusions: GlobMatcher,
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

        if !path.exists() && root.join(folder).join(PackageJson::FILE_NAME).is_file() {
            return Ok(PnpmWorkspace {
                folder: folder.to_owned(),
                members: None,
                overrides: BTreeMap::new(),
            });
        }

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
            members: Some(PnpmMemberFilter {
                inclusions: GlobMatcher::new(inclusions)?,
                exclusions: GlobMatcher::new(exclusions.iter().map(|pattern| &pattern[1..]))?,
            }),
            overrides: file.overrides,
        })
    }

    pub fn find_packages(&self, tree: &FileTree<'_>) -> Result<Vec<Package>> {
        let Some(members) = &self.members else {
            return Ok(PackageJson::read(tree.root(), &self.folder)?
                .into_package(|name, specifier| self.resolve_target(name, specifier))
                .into_iter()
                .collect());
        };

        let manifests = tree.files(&self.folder, |path| {
            path.file_name()
                .is_some_and(|name| name == PackageJson::FILE_NAME)
        });
        let mut packages = Vec::new();

        for manifest in manifests {
            let folder = manifest.parent().unwrap_or(Path::new("")).to_path_buf();

            if members.contains(&self.folder, &folder)
                && let Some(package) = PackageJson::read(tree.root(), &folder)?
                    .into_package(|name, specifier| self.resolve_target(name, specifier))
            {
                packages.push(package);
            }
        }

        Ok(packages)
    }

    fn resolve_target(&self, name: &str, specifier: &str) -> Option<Target> {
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
}

impl PnpmMemberFilter {
    fn contains(&self, workspace: &Path, folder: &Path) -> bool {
        let inside = folder.strip_prefix(workspace).unwrap_or(folder).to_slash();

        !inside.is_empty() && self.inclusions.matches(&inside) && !self.exclusions.matches(&inside)
    }
}
