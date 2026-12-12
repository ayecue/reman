use std::path::PathBuf;

use anyhow::{Context, Result};
use reman_es_core::Package;

pub struct CargoHome {
    root: PathBuf,
}

impl CargoHome {
    pub fn new(root: PathBuf) -> Self {
        CargoHome { root }
    }

    pub fn find() -> Result<Self> {
        let root = match std::env::var_os("CARGO_HOME").filter(|path| !path.is_empty()) {
            Some(path) => PathBuf::from(path),
            None => std::env::home_dir()
                .context("no CARGO_HOME and no home folder")?
                .join(".cargo"),
        };

        Ok(CargoHome::new(root))
    }

    /// Cargo does not refresh registry sources for an unchanged version, so publication can use stale sources.
    pub fn remove_registry_sources(&self, packages: &[&Package]) -> Result<()> {
        let sources = self.root.join("registry").join("src");

        if !sources.is_dir() {
            return Ok(());
        }

        let package_folder_names = packages
            .iter()
            .filter_map(|package| {
                let version = package.version.as_deref()?;

                Some(format!("{}-{version}", package.name))
            })
            .collect::<Vec<_>>();

        for registry in
            std::fs::read_dir(&sources).with_context(|| format!("reading {}", sources.display()))?
        {
            let registry = registry?;

            if !registry.file_name().to_string_lossy().starts_with('-')
                || !registry.file_type()?.is_dir()
            {
                continue;
            }

            for package_folder_name in &package_folder_names {
                let package_folder = registry.path().join(package_folder_name);

                if package_folder.is_dir() {
                    std::fs::remove_dir_all(&package_folder)
                        .with_context(|| format!("removing {}", package_folder.display()))?;
                }
            }
        }

        Ok(())
    }
}
