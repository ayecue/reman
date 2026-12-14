use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{Dependency, PathExt, Scope, Target};
use toml::{Table, Value};

const DEPENDENCY_TABLES: [(&str, Scope); 3] = [
    ("dependencies", Scope::Normal),
    ("build-dependencies", Scope::Normal),
    ("dev-dependencies", Scope::Dev),
];

pub struct CargoManifest {
    pub folder: PathBuf,
    document: Table,
}

impl CargoManifest {
    pub const FILE_NAME: &str = "Cargo.toml";

    pub fn read(root: &Path, folder: &Path) -> Result<Self> {
        let path = root.join(folder).join(Self::FILE_NAME);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let document =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;

        Ok(CargoManifest {
            folder: folder.to_owned(),
            document,
        })
    }

    pub fn workspace(&self) -> Option<&Table> {
        self.document.get("workspace").and_then(Value::as_table)
    }

    fn package(&self) -> Option<&Table> {
        self.document.get("package").and_then(Value::as_table)
    }

    pub fn name(&self) -> Result<Option<&str>> {
        let Some(package) = self.package() else {
            return Ok(None);
        };
        let name = package.get("name").and_then(Value::as_str);

        name.map(Some)
            .with_context(|| format!("{}: [package] without a name", self.folder.to_slash()))
    }

    pub fn version(&self, workspace_version: Option<&str>) -> Option<String> {
        match self.package()?.get("version")? {
            Value::String(version) => Some(version.clone()),
            Value::Table(version)
                if version.get("workspace").and_then(Value::as_bool) == Some(true) =>
            {
                workspace_version.map(str::to_owned)
            }
            _ => None,
        }
    }

    pub fn names_workspace(&self) -> bool {
        self.package()
            .is_some_and(|package| package.contains_key("workspace"))
    }

    pub fn inherits_version(&self) -> bool {
        self.package()
            .and_then(|package| package.get("version"))
            .and_then(|version| version.get("workspace"))
            .and_then(Value::as_bool)
            == Some(true)
    }

    pub fn is_private(&self) -> bool {
        matches!(
            self.package().and_then(|package| package.get("publish")),
            Some(Value::Boolean(false))
        )
    }

    pub fn has_binary(&self, root: &Path) -> bool {
        self.document.contains_key("bin") || root.join(&self.folder).join("src/main.rs").exists()
    }

    pub fn has_library(&self, root: &Path) -> bool {
        self.document.contains_key("lib") || root.join(&self.folder).join("src/lib.rs").exists()
    }

    pub fn dependencies(
        &self,
        workspace_folder: &Path,
        workspace_dependencies: &Table,
    ) -> Vec<Dependency> {
        let targets = self
            .document
            .get("target")
            .and_then(Value::as_table)
            .into_iter()
            .flat_map(|targets| targets.values())
            .filter_map(Value::as_table);
        let mut dependencies = Vec::new();

        for declarations in std::iter::once(&self.document).chain(targets) {
            for (key, scope) in DEPENDENCY_TABLES {
                for (dependency_name, dependency) in declarations
                    .get(key)
                    .and_then(Value::as_table)
                    .into_iter()
                    .flatten()
                {
                    let path = match dependency {
                        Value::Table(dependency)
                            if dependency.get("workspace").and_then(Value::as_bool)
                                == Some(true) =>
                        {
                            workspace_dependencies
                                .get(dependency_name)
                                .and_then(|dependency| dependency.get("path"))
                                .and_then(Value::as_str)
                                .map(|path| workspace_folder.join(path))
                        }
                        Value::Table(dependency) => dependency
                            .get("path")
                            .and_then(Value::as_str)
                            .map(|path| self.folder.join(path)),
                        _ => None,
                    };

                    if let Some(path) = path {
                        dependencies.push(Dependency {
                            target: Target::Path(path.normalize()),
                            scope,
                        });
                    }
                }
            }
        }

        dependencies
    }
}
