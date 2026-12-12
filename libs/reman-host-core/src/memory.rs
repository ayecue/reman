use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Result;

use super::{Host, Release, RemoteRepository};

#[derive(Clone, Default)]
pub struct MemoryHost {
    state: Arc<Mutex<MemoryHostState>>,
}

#[derive(Default)]
struct MemoryHostState {
    tags: BTreeSet<String>,
    releases: Vec<MemoryRelease>,
    tokens: Vec<Option<String>>,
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
}

struct MemoryRemoteRepository {
    host: MemoryHost,
    repository: String,
}

impl MemoryHost {
    pub const NAME: &str = "memory";
    pub const TOKEN_VARIABLE: &str = "REMAN_MEMORY_TOKEN";

    pub fn tokens(&self) -> Vec<Option<String>> {
        self.lock().tokens.clone()
    }

    pub fn add_tag(&self, tag: &str) {
        self.lock().tags.insert(tag.to_owned());
    }

    pub fn releases(&self) -> Vec<MemoryRelease> {
        self.lock().releases.clone()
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

    fn connect(&self, repository: &str, token: Option<&str>) -> Result<Box<dyn RemoteRepository>> {
        self.lock().tokens.push(token.map(str::to_owned));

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

    fn create_release(&self, release: &Release<'_>) -> Result<()> {
        let mut state = self.host.lock();

        state.tags.insert(release.tag.to_owned());
        state.releases.push(MemoryRelease {
            repository: self.repository.clone(),
            tag: release.tag.to_owned(),
            commit: release.commit.to_owned(),
            title: release.title.to_owned(),
            notes: release.notes.to_owned(),
            draft: release.draft,
            latest: release.latest,
        });

        Ok(())
    }
}
