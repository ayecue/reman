use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use reman_http::HttpClient;
use sha2::{Digest, Sha256};

use super::catalog::WorkerBinary;
use super::connection::{WorkerConnection, WorkerStart};
use super::credential::CredentialSet;
use super::description::WorkerDescription;
use super::file_url::FileUrl;
use super::lock::{LockedWorker, WorkerLock};

/// `workers/<name>/<version>/` stores the platform binary and its description; only `install` uses the network.
#[derive(Clone, Debug)]
pub struct WorkerStore {
    root: PathBuf,
    target: String,
}

#[derive(Debug)]
pub struct WorkerStatus {
    pub name: String,
    pub version: String,
    pub kinds: Vec<String>,
    pub state: WorkerState,
}

#[derive(Debug, Eq, PartialEq)]
pub enum WorkerState {
    Ready(PathBuf),
    Absent,
    Corrupt,
    NoDescription,
    NoBinary,
}

impl WorkerStore {
    const BINARY_LIMIT: u64 = 1 << 30;
    const INSTALL: &str = "run `reman workers install`";

    pub fn new(root: PathBuf, target: &str) -> Self {
        WorkerStore {
            root,
            target: target.to_owned(),
        }
    }

    pub fn find() -> Result<Self> {
        Ok(Self::new(
            Self::find_cache(std::env::consts::OS, |name| std::env::var_os(name))?.join("workers"),
            &Self::host_target(),
        ))
    }

    pub fn find_cache(os: &str, variable: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf> {
        let folder = |name: &str| {
            variable(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let home = || folder("HOME").context("HOME is not set, so reman finds no cache folder");
        let cache = match os {
            "macos" => home()?.join("Library").join("Caches"),
            "windows" => folder("LOCALAPPDATA")
                .context("LOCALAPPDATA is not set, so reman finds no cache folder")?,
            // XDG paths start with `/`; `is_absolute` would also require a drive on a Windows host.
            _ => match folder("XDG_CACHE_HOME").filter(|path| path.has_root()) {
                Some(path) => path,
                None => home()?.join(".cache"),
            },
        };

        Ok(cache.join("reman"))
    }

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

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn folder(&self, name: &str, worker: &LockedWorker) -> PathBuf {
        self.root.join(name).join(&worker.version)
    }

    pub fn find_binary<'a>(
        &self,
        name: &str,
        worker: &'a LockedWorker,
    ) -> Result<&'a WorkerBinary> {
        worker.targets.get(&self.target).with_context(|| {
            format!(
                "{name} {} has no binary for this platform, {} (it has {})",
                worker.version,
                self.target,
                worker
                    .targets
                    .keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
    }

    pub fn binary_path(&self, name: &str, worker: &LockedWorker) -> Result<PathBuf> {
        Ok(self
            .folder(name, worker)
            .join(self.find_binary(name, worker)?.file_name()?))
    }

    pub fn description_path(&self, name: &str, worker: &LockedWorker) -> PathBuf {
        self.folder(name, worker).join(WorkerDescription::FILE_NAME)
    }

    /// Binary verification is deferred until the worker starts.
    pub fn read_description(&self, name: &str, worker: &LockedWorker) -> Result<WorkerDescription> {
        let path = self.description_path(name, worker);

        if !path.exists() {
            bail!(
                "{name} {} isn't installed: {}",
                worker.version,
                Self::INSTALL
            );
        }

        WorkerDescription::read(&path)
    }

    /// Requires the SHA-256 pinned by the lock.
    pub fn verify(&self, name: &str, worker: &LockedWorker) -> Result<PathBuf> {
        let binary = self.find_binary(name, worker)?;
        let path = self.binary_path(name, worker)?;

        match std::fs::read(&path) {
            Ok(bytes) if Self::hash(&bytes) == binary.sha256 => Ok(path),
            Ok(_) => bail!(
                "the installed {} doesn't match {}: {}",
                path.display(),
                WorkerLock::FILE_NAME,
                Self::INSTALL
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => bail!(
                "{name} {} for {} isn't installed: {}",
                worker.version,
                self.target,
                Self::INSTALL
            ),
            Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
        }
    }

    pub fn install(
        &self,
        lock: &WorkerLock,
        root: &Path,
        environment: &[(OsString, OsString)],
    ) -> Result<Vec<String>> {
        let mut report = Vec::new();

        for (name, worker) in &lock.workers {
            let is_ready =
                self.verify(name, worker).is_ok() && self.description_path(name, worker).exists();

            if is_ready {
                report.push(format!("{name} {}: installed", worker.version));

                continue;
            }

            let binary = self.find_binary(name, worker)?;
            let path = self.binary_path(name, worker)?;
            // Another build of the same version, such as a development build, is replaced.
            let is_replacement = path.exists() && self.verify(name, worker).is_err();

            if self.verify(name, worker).is_err() {
                let bytes = Self::download(&binary.url, Self::BINARY_LIMIT)?;
                let hash = Self::hash(&bytes);

                if hash != binary.sha256 {
                    bail!(
                        "{} has SHA-256 {hash}, but {} pins {}, so nothing is installed; if the release was \
                         replaced on purpose, `reman workers update {name}` pins its current binaries",
                        binary.url,
                        WorkerLock::FILE_NAME,
                        binary.sha256
                    );
                }

                Self::save_binary(&path, &bytes)?;
            }

            let start = WorkerStart::Program {
                path: path.clone(),
                environment: environment.to_vec(),
            };
            let connection =
                WorkerConnection::start(name, &start, root, 0, &CredentialSet::default())?;
            let description = connection.description();

            if let Some(kind) = worker
                .kinds()
                .into_iter()
                .find(|kind| !description.serves(*kind))
            {
                bail!(
                    "{name} {} doesn't describe the protocol {}, which {} locks it for",
                    worker.version,
                    kind.protocol(),
                    WorkerLock::FILE_NAME
                );
            }

            description.write(&self.description_path(name, worker))?;
            report.push(if is_replacement {
                format!(
                    "{name} {}: installed {}, replacing a binary that didn't match {}",
                    worker.version,
                    path.display(),
                    WorkerLock::FILE_NAME
                )
            } else {
                format!("{name} {}: installed {}", worker.version, path.display())
            });

            if Self::is_development_version(&worker.version) {
                for version in self.remove_development_versions(name, &worker.version)? {
                    report.push(format!("{name} {version}: removed, a development build"));
                }
            }
        }

        Ok(report)
    }

    /// A build of a commit, such as `1.1.0+dev.0e5721e`, which `scripts/install-workers.sh` lists.
    fn is_development_version(version: &str) -> bool {
        semver::Version::parse(version)
            .is_ok_and(|version| version.build.as_str().split('.').next() == Some("dev"))
    }

    /// Removes the worker's development builds other than `current`; released versions stay.
    fn remove_development_versions(&self, name: &str, current: &str) -> Result<Vec<String>> {
        let folder = self.root.join(name);
        let mut removals = Vec::new();

        for entry in
            std::fs::read_dir(&folder).with_context(|| format!("reading {}", folder.display()))?
        {
            let entry = entry.with_context(|| format!("reading {}", folder.display()))?;
            let version = entry.file_name().to_string_lossy().into_owned();

            if version != current && Self::is_development_version(&version) {
                std::fs::remove_dir_all(entry.path())
                    .with_context(|| format!("removing {}", entry.path().display()))?;
                removals.push(version);
            }
        }

        removals.sort();

        Ok(removals)
    }

    pub fn list(&self, lock: &WorkerLock) -> Vec<WorkerStatus> {
        lock.workers
            .iter()
            .map(|(name, worker)| {
                let state = match self.binary_path(name, worker) {
                    Err(_) => WorkerState::NoBinary,
                    Ok(path) => match self.verify(name, worker) {
                        Ok(_) if self.description_path(name, worker).exists() => {
                            WorkerState::Ready(path)
                        }
                        Ok(_) => WorkerState::NoDescription,
                        Err(_) if path.exists() => WorkerState::Corrupt,
                        Err(_) => WorkerState::Absent,
                    },
                };

                WorkerStatus {
                    name: name.clone(),
                    version: worker.version.clone(),
                    kinds: worker.serves.keys().cloned().collect(),
                    state,
                }
            })
            .collect()
    }

    /// Supports `file://` URLs in addition to HTTP(S).
    pub fn download(url: &str, limit: u64) -> Result<Vec<u8>> {
        WorkerBinary::check_url(url)?;

        if FileUrl::is_file_url(url) {
            let path = FileUrl::to_path(url)?;
            let size = std::fs::metadata(&path)
                .with_context(|| format!("{url} names no file"))?
                .len();

            if size > limit {
                bail!("{url} has {size} bytes, more than {limit}");
            }

            return std::fs::read(&path).with_context(|| format!("reading {url}"));
        }

        HttpClient::new()
            .with_notices(|notice| eprintln!("note: {}", notice.describe()))
            .get(url, limit)?
            .with_context(|| format!("{url} doesn't exist (HTTP 404)"))
    }

    fn save_binary(path: &Path, bytes: &[u8]) -> Result<()> {
        let folder = path.parent().context("an installed binary has a folder")?;
        let mut download = path.as_os_str().to_owned();

        // Concurrent installs may write the same binary.
        download.push(format!(".download-{}", std::process::id()));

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

impl fmt::Display for WorkerState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WorkerState::Ready(path) => write!(formatter, "installed {}", path.display()),
            WorkerState::Absent => write!(formatter, "missing: `reman workers install`"),
            WorkerState::Corrupt => write!(
                formatter,
                "differs from {}: `reman workers install`",
                WorkerLock::FILE_NAME
            ),
            WorkerState::NoDescription => {
                write!(formatter, "not described: `reman workers install`")
            }
            WorkerState::NoBinary => write!(formatter, "no binary for this platform"),
        }
    }
}
