use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use gix::hash::ObjectId;
use gix::revision::walk::Sorting;
use gix::status::UntrackedFiles;
use gix::status::tree_index::TrackRenames;
use gix::traverse::commit::simple::CommitTimeOrder;
use reman_vcs_core::{Checkout, FileSpan, VersionControl};

pub struct Git;

pub struct GitCheckout {
    repository: gix::Repository,
    prefix: PathBuf,
}

impl Git {
    pub const NAME: &str = "git";
}

impl VersionControl for Git {
    fn name(&self) -> &str {
        Self::NAME
    }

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

        let contents =
            std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;

        Ok(Some(gix::objs::compute_hash(
            self.repository.object_hash(),
            gix::objs::Kind::Blob,
            &contents,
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

    fn resolve(&self, revision: &str) -> Result<Option<String>> {
        let Ok(object) = self.repository.rev_parse_single(revision) else {
            return Ok(None);
        };

        Ok(Some(object.object()?.peel_to_commit()?.id.to_string()))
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
            let blob = self.entry_at(info.id, &self.prefix.join(path))?;
            let parent_blobs = info
                .parent_ids()
                .map(|parent| self.entry_at(parent.detach(), &self.prefix.join(path)))
                .collect::<Result<Vec<_>>>()?;
            let changes_path = match parent_blobs.as_slice() {
                [] => blob.is_some(),
                parent_blobs => parent_blobs.iter().all(|parent| *parent != blob),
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
        let mut diff_options = gix::diff::Options::default().with_rewrites(None);

        diff_options.track_path();

        let mut files = Vec::new();

        // gix reports both tree changes and the changes within them.
        for change in self
            .repository
            .diff_tree_to_tree(&base, &head, diff_options)?
        {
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
        Ok(self
            .read(revision, path)?
            .map(|contents| String::from_utf8_lossy(&contents).into_owned()))
    }

    fn read(&self, revision: &str, path: &Path) -> Result<Option<Vec<u8>>> {
        let tree = self
            .repository
            .find_commit(self.commit(revision)?)?
            .tree()?;
        let Some(entry) = tree.lookup_entry_by_path(self.prefix.join(path))? else {
            return Ok(None);
        };

        Ok(Some(entry.object()?.detach().data))
    }

    fn file_history(&self, revision: &str, path: &Path) -> Result<Vec<FileSpan>> {
        let path = self.prefix.join(path);
        let mut spans = Vec::<(FileSpan, Option<ObjectId>)>::new();
        let mut next = Some(self.commit(revision)?);

        while let Some(id) = next {
            let commit = self.repository.find_commit(id)?;
            let blob = commit
                .tree()?
                .lookup_entry_by_path(&path)?
                .map(|entry| entry.object_id());

            match spans.last_mut() {
                Some((span, span_blob)) if *span_blob == blob => span.oldest = id.to_string(),
                _ => spans.push((
                    FileSpan {
                        newest: id.to_string(),
                        oldest: id.to_string(),
                        text: None,
                    },
                    blob,
                )),
            }

            next = commit.parent_ids().next().map(|parent| parent.detach());
        }

        spans
            .into_iter()
            .map(|(span, blob)| {
                let text = match blob {
                    Some(blob) => Some(
                        String::from_utf8_lossy(&self.repository.find_object(blob)?.data)
                            .into_owned(),
                    ),
                    None => None,
                };

                Ok(FileSpan { text, ..span })
            })
            .collect()
    }

    fn tag_commit(&self, tag: &str) -> Result<Option<String>> {
        let reference = format!("refs/tags/{tag}");

        if self
            .repository
            .try_find_reference(reference.as_str())?
            .is_none()
        {
            return Ok(None);
        }

        Ok(Some(self.commit(&reference)?.to_string()))
    }

    fn status(&self) -> Result<Vec<PathBuf>> {
        let changes = self
            .repository
            .status(gix::progress::Discard)?
            .untracked_files(UntrackedFiles::Files)
            .tree_index_track_renames(TrackRenames::Disabled)
            .into_iter(Vec::new())?;
        let mut paths = Vec::new();

        for change in changes {
            paths.extend(self.resolve_relative_path(change?.location())?);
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
