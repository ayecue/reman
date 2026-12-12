use std::path::PathBuf;

use anyhow::{Context, Result};
use reman_es_core::Package;

pub struct CargoHome {
    path: PathBuf,
}

impl CargoHome {
    pub fn new(path: PathBuf) -> Self {
        CargoHome { path }
    }

    /// `CARGO_HOME`, else `.cargo` in the home folder.
    pub fn find() -> Result<Self> {
        let path = match std::env::var_os("CARGO_HOME").filter(|path| !path.is_empty()) {
            Some(path) => PathBuf::from(path),
            None => std::env::home_dir()
                .context("no CARGO_HOME and no home folder")?
                .join(".cargo"),
        };

        Ok(CargoHome::new(path))
    }

    /// `cargo package` and `cargo publish` unpack the crates of their local registry into
    /// `registry/src/-<hash>/<name>-<version>` and never refresh such a folder, so the sources of an earlier run would
    /// stand in for the current ones. Crates.io's `index.crates.io-<hash>` and other crates stay untouched.
    pub fn remove_unpacked_crates(&self, packages: &[&Package]) -> Result<()> {
        let sources = self.path.join("registry").join("src");

        if !sources.is_dir() {
            return Ok(());
        }

        let folder_names = packages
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

            for folder_name in &folder_names {
                let folder = registry.path().join(folder_name);

                if folder.is_dir() {
                    std::fs::remove_dir_all(&folder)
                        .with_context(|| format!("removing {}", folder.display()))?;
                }
            }
        }

        Ok(())
    }
}
