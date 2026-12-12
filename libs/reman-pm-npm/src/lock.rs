use std::collections::BTreeMap;

use anyhow::Result;
use reman_pm_core::RegistryPackage;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct PackageLock {
    #[serde(default)]
    packages: BTreeMap<String, PackageLockEntry>,
}

#[derive(Deserialize)]
struct PackageLockEntry {
    version: Option<String>,
    #[serde(rename = "resolved")]
    tarball: Option<String>,
    #[serde(default)]
    link: bool,
}

impl PackageLock {
    pub const FILE_NAME: &str = "package-lock.json";
    const MODULES: &str = "node_modules/";

    pub fn parse(text: &str) -> Result<Self> {
        Ok(serde_json::from_str(text)?)
    }

    pub fn registry_packages(&self) -> Result<Vec<RegistryPackage>> {
        let mut packages = Vec::new();

        for (path, package) in &self.packages {
            let Some(index) = path.rfind(Self::MODULES) else {
                continue;
            };
            let is_registry = !package.link
                && package
                    .tarball
                    .as_deref()
                    .is_some_and(|tarball| tarball.starts_with("https://"));

            if let (true, Some(version)) = (is_registry, &package.version) {
                packages.push(RegistryPackage {
                    name: path[index + Self::MODULES.len()..].to_owned(),
                    version: semver::Version::parse(version)?,
                });
            }
        }

        Ok(packages)
    }
}
