use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Context, Result, bail};
use reman_http::{AuthorizedClient, HttpRequest, Origin};

use super::{Host, Release, RemoteRepository};

#[derive(Clone, Default)]
pub struct MemoryHost {
    state: Arc<Mutex<MemoryHostState>>,
}

#[derive(Default)]
struct MemoryHostState {
    tags: BTreeSet<String>,
    releases: Vec<MemoryRelease>,
    /// Each connection sends `GET` to it through reman.
    probe_url: Option<String>,
    probe_origin: Option<String>,
    probe_statuses: Vec<u16>,
    has_release_failure: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemoryRelease {
    pub repository: String,
    pub tag: String,
    pub commit: String,
    pub title: String,
    pub notes: String,
    pub draft: bool,
    pub latest: bool,
    /// Names and texts.
    pub assets: Vec<(String, String)>,
}

struct MemoryRemoteRepository {
    host: MemoryHost,
    repository: String,
}

impl MemoryHost {
    pub const NAME: &str = "memory";
    pub const TOKEN_VARIABLE: &str = "REMAN_MEMORY_TOKEN";

    pub fn set_probe_url(&self, url: &str) -> Result<()> {
        let origin = Origin::parse(url)?;
        let mut state = self.lock();

        state.probe_url = Some(url.to_owned());
        state.probe_origin = Some(origin.as_str().to_owned());

        Ok(())
    }

    pub fn probe_statuses(&self) -> Vec<u16> {
        self.lock().probe_statuses.clone()
    }

    pub fn add_tag(&self, tag: &str) {
        self.lock().tags.insert(tag.to_owned());
    }

    pub fn releases(&self) -> Vec<MemoryRelease> {
        self.lock().releases.clone()
    }

    pub fn tags(&self) -> Vec<String> {
        self.lock().tags.iter().cloned().collect()
    }

    pub fn set_release_failure(&self, has_failure: bool) {
        self.lock().has_release_failure = has_failure;
    }

    fn lock(&self) -> MutexGuard<'_, MemoryHostState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl Host for MemoryHost {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn find_repository(&self, remote_url: &str) -> Option<String> {
        remote_url.strip_prefix("memory://").map(str::to_owned)
    }

    fn token_variables(&self) -> &[&str] {
        &[Self::TOKEN_VARIABLE]
    }

    fn token_origins(&self) -> Vec<String> {
        self.lock().probe_origin.iter().cloned().collect()
    }

    fn authorization(&self) -> &str {
        "Bearer {token}"
    }

    fn connect(
        &self,
        repository: &str,
        client: Arc<dyn AuthorizedClient>,
    ) -> Result<Box<dyn RemoteRepository>> {
        let probe_url = self.lock().probe_url.clone();

        if let Some(url) = probe_url {
            let response = client.send(HttpRequest::new("GET", &url))?;

            self.lock().probe_statuses.push(response.status);
        }

        Ok(Box::new(MemoryRemoteRepository {
            host: self.clone(),
            repository: repository.to_owned(),
        }))
    }
}

impl RemoteRepository for MemoryRemoteRepository {
    fn has_tag(&self, tag: &str) -> Result<bool> {
        Ok(self.host.lock().tags.contains(tag))
    }

    fn has_release(&self, tag: &str) -> Result<bool> {
        Ok(self
            .host
            .lock()
            .releases
            .iter()
            .any(|release| release.tag == tag))
    }

    fn create_tag(&self, release: &Release<'_>) -> Result<()> {
        let mut state = self.host.lock();

        if !state.tags.insert(release.tag.to_owned()) {
            bail!("the tag {} exists", release.tag);
        }

        Ok(())
    }

    fn create_release(&self, release: &Release<'_>) -> Result<()> {
        let mut state = self.host.lock();

        if state.has_release_failure {
            bail!("creating the release {} failed", release.tag);
        }

        if !state.tags.contains(release.tag) {
            bail!("the release {} has no tag", release.tag);
        }

        state.releases.push(MemoryRelease {
            repository: self.repository.clone(),
            tag: release.tag.to_owned(),
            commit: release.commit.to_owned(),
            title: release.title.to_owned(),
            notes: release.notes.to_owned(),
            draft: release.draft,
            latest: release.latest,
            assets: Vec::new(),
        });

        Ok(())
    }

    fn release_assets(&self, tag: &str) -> Result<Vec<String>> {
        let state = self.host.lock();
        let release = state
            .releases
            .iter()
            .find(|release| release.tag == tag)
            .with_context(|| format!("no release of {tag}"))?;

        Ok(release
            .assets
            .iter()
            .map(|(name, _)| name.clone())
            .collect())
    }

    fn upload_asset(&self, tag: &str, name: &str, path: &Path) -> Result<()> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut state = self.host.lock();
        let release = state
            .releases
            .iter_mut()
            .find(|release| release.tag == tag)
            .with_context(|| format!("no release of {tag}"))?;

        if release.assets.iter().any(|(asset, _)| asset == name) {
            bail!("the release of {tag} has the asset {name}");
        }

        release.assets.push((name.to_owned(), text));

        Ok(())
    }
}
