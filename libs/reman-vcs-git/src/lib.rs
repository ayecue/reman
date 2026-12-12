use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use gix::hash::ObjectId;
use gix::revision::walk::Sorting;
use gix::status::UntrackedFiles;
use gix::status::tree_index::TrackRenames;
use gix::traverse::commit::simple::CommitTimeOrder;
use reman_vcs_core::{Checkout, VersionControl};

pub struct Git;

pub struct GitCheckout {
    repository: gix::Repository,
    prefix: PathBuf,
}

impl VersionControl for Git {
    fn open(&self, folder: &Path) -> Result<Box<dyn Checkout>> {
        Ok(Box::new(GitCheckout::open(folder)?))
    }
}

impl GitCheckout {
    pub fn open(folder: &Path) -> Result<Self> {
        let repository = gix::discover(folder)
            .with_context(|| format!("{} is in no git repository", folder.display()))?;
        let workdir = repository
            .workdir()
            .context("the repository has no working tree")?;
        let folder = std::fs::canonicalize(folder)?;
        let prefix = folder
            .strip_prefix(std::fs::canonicalize(workdir)?)
            .unwrap_or(Path::new(""))
            .to_path_buf();

        Ok(GitCheckout { repository, prefix })
    }

    fn resolve_relative_path(&self, location: &gix::bstr::BStr) -> Result<Option<PathBuf>> {
        let path = gix::path::to_native_path_on_windows(location)?;

        Ok(path.strip_prefix(&self.prefix).ok().map(Path::to_path_buf))
    }

    fn commit(&self, revision: &str) -> Result<ObjectId> {
        let object = self
            .repository
            .rev_parse_single(revision)
            .with_context(|| format!("`{revision}` names no commit"))?
            .object()?;

        Ok(object.peel_to_commit()?.id)
    }

    fn worktree_blob(&self, path: &Path) -> Result<Option<ObjectId>> {
        let file = self.workdir()?.join(&self.prefix).join(path);

        if !file.is_file() {
            return Ok(None);
        }

        let data = std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;

        Ok(Some(gix::objs::compute_hash(
            self.repository.object_hash(),
            gix::objs::Kind::Blob,
            &data,
        )?))
    }

    fn entry_at(&self, commit: ObjectId, path: &Path) -> Result<Option<ObjectId>> {
        let tree = self.repository.find_commit(commit)?.tree()?;

        Ok(tree
            .lookup_entry_by_path(path)?
            .map(|entry| entry.object_id()))
    }
}

impl Checkout for GitCheckout {
    fn workdir(&self) -> Result<PathBuf> {
        let workdir = self
            .repository
            .workdir()
            .context("the repository has no working tree")?;

        // gix returns a relative workdir when discovery starts at a relative path.
        Ok(std::path::absolute(workdir)?)
    }

    fn resolve(&self, revision: &str) -> Result<String> {
        Ok(self.commit(revision)?.to_string())
    }

    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool> {
        let ancestor = self.commit(ancestor)?;

        for info in self.repository.rev_walk([self.commit(descendant)?]).all()? {
            if info?.id == ancestor {
                return Ok(true);
            }
        }

        Ok(false)
    }

    fn last_commit_of(&self, path: &Path) -> Result<Option<String>> {
        let Ok(head) = self.repository.head_id() else {
            return Ok(None);
        };
        let walk = self
            .repository
            .rev_walk([head.detach()])
            .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
            .all()?;

        for info in walk {
            let info = info?;
            let entry = self.entry_at(info.id, &self.prefix.join(path))?;
            let parents = info
                .parent_ids()
                .map(|parent| self.entry_at(parent.detach(), &self.prefix.join(path)))
                .collect::<Result<Vec<_>>>()?;
            let changes_path = match parents.as_slice() {
                [] => entry.is_some(),
                parents => parents.iter().all(|parent| *parent != entry),
            };

            if changes_path {
                return Ok(Some(info.id.to_string()));
            }
        }

        Ok(None)
    }

    fn diff_paths(&self, base: &str) -> Result<Vec<PathBuf>> {
        let base_commit = self.commit(base)?;
        let base = self.repository.find_commit(base_commit)?.tree()?;
        let head = self.repository.head_commit()?.tree()?;
        let mut options = gix::diff::Options::default().with_rewrites(None);

        options.track_path();

        let mut files = Vec::new();

        // gix reports both tree changes and the changes within them.
        for change in self.repository.diff_tree_to_tree(&base, &head, options)? {
            if !change.entry_mode().is_tree() {
                files.extend(self.resolve_relative_path(change.location())?);
            }
        }

        for file in self.status()? {
            if self.entry_at(base_commit, &self.prefix.join(&file))? != self.worktree_blob(&file)? {
                files.push(file);
            } else {
                files.retain(|other| *other != file);
            }
        }

        files.sort();
        files.dedup();

        Ok(files)
    }

    fn show(&self, revision: &str, path: &Path) -> Result<Option<String>> {
        let tree = self
            .repository
            .find_commit(self.commit(revision)?)?
            .tree()?;
        let Some(entry) = tree.lookup_entry_by_path(self.prefix.join(path))? else {
            return Ok(None);
        };

        Ok(Some(
            String::from_utf8_lossy(&entry.object()?.data).into_owned(),
        ))
    }

    fn tag_commit(&self, tag: &str) -> Result<Option<String>> {
        if !self.has_tag(tag)? {
            return Ok(None);
        }

        self.resolve(&format!("refs/tags/{tag}")).map(Some)
    }

    fn has_tag(&self, tag: &str) -> Result<bool> {
        Ok(self
            .repository
            .try_find_reference(format!("refs/tags/{tag}").as_str())?
            .is_some())
    }

    fn status(&self) -> Result<Vec<PathBuf>> {
        let items = self
            .repository
            .status(gix::progress::Discard)?
            .untracked_files(UntrackedFiles::Files)
            .tree_index_track_renames(TrackRenames::Disabled)
            .into_iter(Vec::new())?;
        let mut paths = Vec::new();

        for item in items {
            paths.extend(self.resolve_relative_path(item?.location())?);
        }

        paths.sort();

        Ok(paths)
    }

    fn is_tracked(&self, path: &Path) -> Result<bool> {
        let index = self.repository.index_or_empty()?;
        let path = self.prefix.join(path);
        let path = gix::path::into_bstr(path.as_path())
            .with_context(|| format!("{} is no UTF-8", path.display()))?;

        Ok(index
            .entry_by_path(&gix::path::to_unix_separators_on_windows(path))
            .is_some())
    }

    fn remote_url(&self) -> Option<String> {
        let remote = self.repository.find_remote("origin").ok()?;
        let url = remote.url(gix::remote::Direction::Fetch)?;

        Some(url.to_bstring().to_string())
    }
}
