use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use indexmap::IndexMap;
use reman_core::config::{PluginProgram, PluginTable};
use reman_core::edits::EditTable;
use reman_es_core::FileTree;
use reman_pm_core::HttpClient;
use sha2::{Digest, Sha256};

use super::cache::PluginCache;
use super::lock::{PluginLock, PluginLockEntry};
use super::manifest::{PluginBinary, PluginManifest};

/// Only `install` and `update` use the network.
#[derive(Clone, Debug)]
pub struct PluginStore {
    cache: PluginCache,
    target: String,
}

#[derive(Debug)]
pub struct PluginStatus {
    pub name: String,
    pub version: Option<String>,
    pub source: String,
    pub state: PluginState,
}

#[derive(Debug, Eq, PartialEq)]
pub enum PluginState {
    Local,
    Present(PathBuf),
    Absent,
    Corrupt,
    NoLockEntry,
    NoBinary,
}

impl PluginStore {
    const BINARY_LIMIT: u64 = 1 << 30;
    const MANIFEST_LIMIT: u64 = 1 << 20;

    pub fn new(cache: PluginCache) -> Self {
        Self::with_target(cache, &Self::host_target())
    }

    pub fn with_target(cache: PluginCache, target: &str) -> Self {
        PluginStore {
            cache,
            target: target.to_owned(),
        }
    }

    /// The release binary's target triple for this build.
    pub fn host_target() -> String {
        let arch = std::env::consts::ARCH;

        match std::env::consts::OS {
            "macos" => format!("{arch}-apple-darwin"),
            "linux" if cfg!(target_env = "musl") => format!("{arch}-unknown-linux-musl"),
            "linux" => format!("{arch}-unknown-linux-gnu"),
            "windows" if cfg!(target_env = "gnu") => format!("{arch}-pc-windows-gnu"),
            "windows" => format!("{arch}-pc-windows-msvc"),
            os => format!("{arch}-unknown-{os}"),
        }
    }

    pub fn cache(&self) -> &PluginCache {
        &self.cache
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    /// Does not download the binary.
    pub fn locate(&self, root: &Path, name: &str, source: &str) -> Result<PathBuf> {
        let lock = PluginLock::read(root)?;
        let (plugin, binary) = self.find_binary(&lock, name, source)?;
        let path = self
            .cache
            .binary_path(name, &plugin.version, &self.target, binary)?;
        let install = "run `reman plugins install`";

        match std::fs::read(&path) {
            Ok(bytes) if Self::hash(&bytes) == binary.sha256 => Ok(path),
            Ok(_) => bail!(
                "the cached binary {} doesn't match {}: {install}",
                path.display(),
                PluginLock::FILE_NAME
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => bail!(
                "{name} {} for {} isn't installed: {install}",
                plugin.version,
                self.target
            ),
            Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
        }
    }

    pub fn install(
        &self,
        root: &Path,
        plugins: &IndexMap<String, PluginTable>,
    ) -> Result<Vec<String>> {
        let lock = PluginLock::read(root)?;
        let mut report = Vec::new();

        for (name, table) in plugins {
            let PluginProgram::Release { source } = Self::program(name, table)? else {
                report.push(format!("{name}: a path program, built by reman"));

                continue;
            };
            let (plugin, binary) = self.find_binary(&lock, name, source)?;
            let path = self
                .cache
                .binary_path(name, &plugin.version, &self.target, binary)?;

            if std::fs::read(&path).is_ok_and(|bytes| Self::hash(&bytes) == binary.sha256) {
                report.push(format!(
                    "{name} {}: cached at {}",
                    plugin.version,
                    path.display()
                ));

                continue;
            }

            let bytes = Self::download(&binary.url, Self::BINARY_LIMIT)?;
            let hash = Self::hash(&bytes);

            if hash != binary.sha256 {
                bail!(
                    "{} has SHA-256 {hash}, but {} pins {}, so nothing is installed; if the release was \
                     replaced on purpose, `reman plugins update {name}` pins its current binaries",
                    binary.url,
                    PluginLock::FILE_NAME,
                    binary.sha256
                );
            }

            Self::save_binary(&path, &bytes)?;
            report.push(format!(
                "{name} {}: installed {}",
                plugin.version,
                path.display()
            ));
        }

        Ok(report)
    }

    pub fn update(
        &self,
        root: &Path,
        plugins: &IndexMap<String, PluginTable>,
        names: &[String],
    ) -> Result<(EditTable, Vec<String>)> {
        let mut lock = PluginLock::read(root)?;
        let mut report = Vec::new();

        for name in names {
            let table = plugins
                .get(name)
                .with_context(|| format!("reman.toml has no [plugins.{name}]"))?;

            if !matches!(Self::program(name, table)?, PluginProgram::Release { .. }) {
                bail!("[plugins.{name}] has a `path`, not a `source`");
            }
        }

        if names.is_empty() {
            lock.plugins.retain(|name, _| {
                plugins
                    .get(name)
                    .is_some_and(|table| table.source.is_some())
            });
        }

        for (name, table) in plugins {
            let PluginProgram::Release { source } = Self::program(name, table)? else {
                continue;
            };

            if !names.is_empty() && !names.contains(name) {
                continue;
            }

            let manifest = Self::read_manifest(source, table)
                .with_context(|| format!("the manifest of [plugins.{name}], {source}"))?;
            let previous = lock.plugins.get(name).map(|plugin| plugin.version.clone());

            report.push(match previous {
                Some(previous) if previous == manifest.version => {
                    format!("{name} {previous}")
                }
                Some(previous) => format!("{name} {previous} -> {}", manifest.version),
                None => format!("{name} {}", manifest.version),
            });
            lock.plugins
                .insert(name.clone(), PluginLockEntry::new(source, manifest));
        }

        let mut edits = EditTable::new(FileTree::new(root, &[]));
        let path = Path::new(PluginLock::FILE_NAME);
        let text = lock.render()?;

        if edits.read(path)?.as_ref() != Some(&text) {
            edits.write(path, text);
        }

        Ok((edits, report))
    }

    pub fn list(
        &self,
        root: &Path,
        plugins: &IndexMap<String, PluginTable>,
    ) -> Result<Vec<PluginStatus>> {
        let lock = PluginLock::read(root)?;
        let mut statuses = Vec::new();

        for (name, table) in plugins {
            let status = match Self::program(name, table)? {
                PluginProgram::Local { path, .. } => PluginStatus {
                    name: name.clone(),
                    version: None,
                    source: format!("path {path}"),
                    state: PluginState::Local,
                },
                PluginProgram::Release { source } => {
                    let plugin = lock
                        .plugins
                        .get(name)
                        .filter(|plugin| plugin.source == source);
                    let state = match plugin {
                        None => PluginState::NoLockEntry,
                        Some(plugin) => match plugin.binaries.get(&self.target) {
                            None => PluginState::NoBinary,
                            Some(binary) => {
                                let path = self.cache.binary_path(
                                    name,
                                    &plugin.version,
                                    &self.target,
                                    binary,
                                )?;

                                match std::fs::read(&path) {
                                    Ok(bytes) if Self::hash(&bytes) == binary.sha256 => {
                                        PluginState::Present(path)
                                    }
                                    Ok(_) => PluginState::Corrupt,
                                    Err(_) => PluginState::Absent,
                                }
                            }
                        },
                    };

                    PluginStatus {
                        name: name.clone(),
                        version: plugin.map(|plugin| plugin.version.clone()),
                        source: source.to_owned(),
                        state,
                    }
                }
            };

            statuses.push(status);
        }

        Ok(statuses)
    }

    fn program<'a>(name: &str, table: &'a PluginTable) -> Result<PluginProgram<'a>> {
        table
            .program()
            .with_context(|| format!("reman.toml: [plugins.{name}]"))
    }

    fn find_binary<'a>(
        &self,
        lock: &'a PluginLock,
        name: &str,
        source: &str,
    ) -> Result<(&'a PluginLockEntry, &'a PluginBinary)> {
        let update = format!("run `reman plugins update {name}`");
        let Some(plugin) = lock.plugins.get(name) else {
            bail!(
                "{} pins no plugin `{name}`: {update}",
                PluginLock::FILE_NAME
            );
        };

        if plugin.source != source {
            bail!(
                "{} pins `{name}` to {}, but reman.toml names {source}: {update}",
                PluginLock::FILE_NAME,
                plugin.source
            );
        }

        let binary = plugin.binaries.get(&self.target).with_context(|| {
            format!(
                "{name} {} has no binary for this platform, {} (it has {})",
                plugin.version,
                self.target,
                plugin
                    .binaries
                    .keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;

        Ok((plugin, binary))
    }

    fn read_manifest(source: &str, table: &PluginTable) -> Result<PluginManifest> {
        let bytes = Self::download(source, Self::MANIFEST_LIMIT)?;
        let manifest = PluginManifest::parse(std::str::from_utf8(&bytes)?)?;

        for ecosystem in &table.ecosystems {
            if !manifest.ecosystems.contains(ecosystem) {
                bail!(
                    "{} {} serves no ecosystem `{ecosystem}`",
                    manifest.name,
                    manifest.version
                );
            }
        }

        for manager in &table.package_managers {
            if !manifest.package_managers.contains(manager) {
                bail!(
                    "{} {} serves no package manager `{manager}`",
                    manifest.name,
                    manifest.version
                );
            }
        }

        Ok(manifest)
    }

    fn download(url: &str, limit: u64) -> Result<Vec<u8>> {
        PluginBinary::check_url(url)?;

        HttpClient::new()
            .get(url, limit)?
            .with_context(|| format!("{url} doesn't exist (HTTP 404)"))
    }

    fn save_binary(path: &Path, bytes: &[u8]) -> Result<()> {
        let folder = path.parent().context("a cached binary has a folder")?;
        let mut download = path.as_os_str().to_owned();

        download.push(".download");

        let download = PathBuf::from(download);

        std::fs::create_dir_all(folder)
            .with_context(|| format!("creating {}", folder.display()))?;
        std::fs::write(&download, bytes)
            .with_context(|| format!("writing {}", download.display()))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            std::fs::set_permissions(&download, std::fs::Permissions::from_mode(0o755))?;
        }

        std::fs::rename(&download, path)
            .with_context(|| format!("moving the download to {}", path.display()))
    }

    pub fn hash(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

impl fmt::Display for PluginState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PluginState::Local => write!(formatter, "built by reman"),
            PluginState::Present(path) => write!(formatter, "cached {}", path.display()),
            PluginState::Absent => write!(formatter, "missing: `reman plugins install`"),
            PluginState::Corrupt => write!(
                formatter,
                "differs from {}: `reman plugins install`",
                PluginLock::FILE_NAME
            ),
            PluginState::NoLockEntry => write!(formatter, "not locked: `reman plugins update`"),
            PluginState::NoBinary => write!(formatter, "no binary for this platform"),
        }
    }
}
