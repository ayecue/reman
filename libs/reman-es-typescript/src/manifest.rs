use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use jsonc_parser::ParseOptions;
use jsonc_parser::cst::CstRootNode;
use reman_es_core::{Dependency, Package, PathExt, Scope, Target};
use serde_json::Value;

const DEPENDENCY_FIELDS: [(&str, Scope); 4] = [
    ("dependencies", Scope::Normal),
    ("peerDependencies", Scope::Normal),
    ("optionalDependencies", Scope::Normal),
    ("devDependencies", Scope::Dev),
];

pub struct PackageJson {
    folder: PathBuf,
    document: Value,
}

impl PackageJson {
    pub const FILE_NAME: &str = "package.json";

    pub fn read(root: &Path, folder: &Path) -> Result<Self> {
        let path = root.join(folder).join(Self::FILE_NAME);
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let json =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;

        Ok(PackageJson {
            folder: folder.to_owned(),
            document: json,
        })
    }

    pub fn names_package_manager(root: &Path, folder: &Path, manager: &str) -> Result<bool> {
        if !root.join(folder).join(Self::FILE_NAME).is_file() {
            return Ok(false);
        }

        Ok(Self::read(root, folder)?
            .field("packageManager")
            .and_then(Value::as_str)
            .and_then(|value| value.split_once('@'))
            .is_some_and(|(name, _)| name == manager))
    }

    pub fn name(&self) -> Option<&str> {
        self.document.get("name")?.as_str()
    }

    pub fn field(&self, name: &str) -> Option<&Value> {
        self.document.get(name)
    }

    pub fn into_package(
        self,
        resolve_target: impl Fn(&str, &str) -> Option<Target>,
    ) -> Option<Package> {
        let name = self.name()?.to_owned();

        Some(Package {
            name,
            version: self
                .document
                .get("version")
                .and_then(Value::as_str)
                .map(str::to_owned),
            version_group: None,
            dependencies: self.dependencies(resolve_target),
            references: Vec::new(),
            is_private: self.document.get("private").and_then(Value::as_bool) == Some(true),
            binary: self.document.get("bin").is_some(),
            library: true,
            path: self.folder,
        })
    }

    pub fn replace_version(text: &str, previous: &str, version: &str) -> Result<String> {
        let root = CstRootNode::parse(text, &ParseOptions::default())
            .map_err(|error| anyhow!("{error}"))?;
        let property = root.object_value().and_then(|object| object.get("version"));
        let current = property
            .as_ref()
            .and_then(|property| property.value())
            .and_then(|value| value.as_string_lit())
            .and_then(|literal| literal.decoded_value().ok());

        match property {
            Some(property) if current.as_deref() == Some(previous) => {
                property.set_value(version.into());

                Ok(root.to_string())
            }
            _ => bail!("no top-level \"version\": \"{previous}\" to replace"),
        }
    }

    fn dependencies(
        &self,
        resolve_target: impl Fn(&str, &str) -> Option<Target>,
    ) -> Vec<Dependency> {
        let mut dependencies = Vec::new();

        for (field, scope) in DEPENDENCY_FIELDS {
            for (name, specifier) in self
                .document
                .get(field)
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                let specifier = specifier.as_str().unwrap_or_default();
                let target = resolve_target(name, specifier).or_else(|| {
                    Self::extract_local_path(specifier)
                        .map(|link| Target::Path(self.folder.join(link).normalize()))
                });

                if let Some(target) = target {
                    dependencies.push(Dependency { target, scope });
                }
            }
        }

        dependencies
    }

    pub fn extract_local_path(specifier: &str) -> Option<&str> {
        specifier
            .strip_prefix("link:")
            .or_else(|| specifier.strip_prefix("file:"))
    }
}
