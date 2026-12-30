use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};

use super::commit_tree::CommitTree;
use crate::changes::{ReleaseHistory, ReleaseRecord};
use crate::checkout::{Checkout, CommitId};
use crate::release::plan::{Change, Plan};
use crate::repository::Repository;

/// Plans past releases again, each with the version groups and dependencies of its own commit, which may have changed
/// since.
pub(super) struct ReleaseReplay<'a> {
    repository: &'a Repository,
    git: &'a Checkout,
    release_repositories: BTreeMap<String, ReleaseRepository>,
}

struct ReleaseRepository {
    repository: Repository,
    /// Dropping it removes the files of `repository`.
    _tree: CommitTree,
}

impl<'a> ReleaseReplay<'a> {
    pub fn new(repository: &'a Repository, git: &'a Checkout) -> Self {
        ReleaseReplay {
            repository,
            git,
            release_repositories: BTreeMap::new(),
        }
    }

    /// The projects of `nodes` whose recorded versions follow from the releases since `version_base` and from the
    /// change files consumed after the last of them.
    pub fn find_reproduced_versions(
        &mut self,
        history: &mut ReleaseHistory<'_>,
        version_base: &str,
        nodes: &BTreeSet<usize>,
    ) -> Result<BTreeSet<usize>> {
        let mut reproduced = nodes.clone();
        let mut base = version_base.to_owned();

        for commit in history.find_release_commits_since(version_base) {
            let base_record = history.read_record(&base)?.cloned().unwrap_or_default();
            let record = history.read_record(&commit)?.cloned().unwrap_or_default();
            let versions = self
                .plan_release(&commit, &base, &base_record)
                .with_context(|| format!("planning the release {}", CommitId::short(&commit)))?;

            self.retain_reproduced(&mut reproduced, &versions, &record);
            base = commit;
        }

        let base_record = history.read_record(&base)?.cloned().unwrap_or_default();
        let record = self.repository.changes().record()?.unwrap_or_default();
        let versions = Self::plan_versions(self.repository, self.git, &base, &base_record)?;

        self.retain_reproduced(&mut reproduced, &versions, &record);

        Ok(reproduced)
    }

    fn retain_reproduced(
        &self,
        nodes: &mut BTreeSet<usize>,
        versions: &BTreeMap<String, String>,
        record: &ReleaseRecord,
    ) {
        nodes.retain(|node| {
            let id = &self.repository.nodes[*node].id;

            versions.get(id) == record.versions.get(id)
        });
    }

    fn plan_release(
        &mut self,
        commit: &str,
        base: &str,
        base_record: &ReleaseRecord,
    ) -> Result<BTreeMap<String, String>> {
        if !self.release_repositories.contains_key(commit) {
            let tree = CommitTree::write(self.repository, self.git, commit)?;

            self.release_repositories.insert(
                commit.to_owned(),
                ReleaseRepository {
                    repository: tree.load(self.repository)?,
                    _tree: tree,
                },
            );
        }

        Self::plan_versions(
            &self.release_repositories[commit].repository,
            self.git,
            base,
            base_record,
        )
    }

    /// The versions of `base_record`, raised by the change files that `repository` consumed since `base`.
    fn plan_versions(
        repository: &Repository,
        git: &Checkout,
        base: &str,
        base_record: &ReleaseRecord,
    ) -> Result<BTreeMap<String, String>> {
        let changes = repository
            .changes()
            .release_files_since(git, base)?
            .iter()
            .map(|file| Change::resolve_history(repository, file))
            .collect::<Result<Vec<_>>>()?;
        let plan = Plan::from_record(repository, &changes, Some(base_record))?;
        let mut versions = base_record
            .versions
            .iter()
            .map(|(id, version)| (id.clone(), version.clone()))
            .collect::<BTreeMap<_, _>>();

        for release in plan.releases {
            versions.insert(repository.nodes[release.node].id.clone(), release.version);
        }

        Ok(versions)
    }
}
