use std::path::Path;
use std::process::Command;

use reman_vcs_core::{Checkout, MemoryVcs, VersionControl};
use reman_vcs_git::Git;
use tempfile::TempDir;

pub struct VcsFixture {
    pub directory: TempDir,
    memory: Option<MemoryVcs>,
}

impl VcsFixture {
    pub fn create_all() -> [VcsFixture; 2] {
        let git = VcsFixture {
            directory: tempfile::tempdir().unwrap(),
            memory: None,
        };
        let directory = tempfile::tempdir().unwrap();
        let memory = VcsFixture {
            memory: Some(MemoryVcs::new(directory.path())),
            directory,
        };

        git.run_git(&["init", "--quiet", "--initial-branch=main"]);

        [git, memory]
    }

    pub fn root(&self) -> &Path {
        self.directory.path()
    }

    pub fn write_file(&self, path: &str, text: &str) -> &Self {
        let absolute = self.root().join(path);

        std::fs::create_dir_all(absolute.parent().unwrap()).unwrap();
        std::fs::write(absolute, text).unwrap();

        self
    }

    pub fn commit(&self) -> &Self {
        match &self.memory {
            Some(memory) => {
                memory.commit().unwrap();
            }
            None => {
                self.run_git(&["add", "--all"]);
                self.run_git(&[
                    "-c",
                    "user.name=test",
                    "-c",
                    "user.email=test@example.com",
                    "commit",
                    "--quiet",
                    "--allow-empty",
                    "-m",
                    "commit",
                ]);
            }
        }

        self
    }

    pub fn tag(&self, name: &str) -> &Self {
        match &self.memory {
            Some(memory) => memory.tag(name).unwrap(),
            None => self.run_git(&["tag", name]),
        }

        self
    }

    pub fn open(&self, folder: &Path) -> Box<dyn Checkout> {
        match &self.memory {
            Some(memory) => memory.open(folder).unwrap(),
            None => Git.open(folder).unwrap(),
        }
    }

    pub fn name(&self) -> &'static str {
        if self.memory.is_some() {
            "memory"
        } else {
            "git"
        }
    }

    /// `git rebase --exec` sets `GIT_DIR` and other variables that redirect nested Git commands to another repository.
    fn run_git(&self, args: &[&str]) {
        let mut command = Command::new("git");

        for (variable, _) in std::env::vars_os() {
            if variable.to_string_lossy().starts_with("GIT_") {
                command.env_remove(variable);
            }
        }

        let status = command
            .args(args)
            .current_dir(self.root())
            .status()
            .unwrap();

        assert!(status.success(), "git {args:?}");
    }
}

pub fn create_histories() -> [(VcsFixture, String); 2] {
    VcsFixture::create_all().map(|fixture| {
        fixture
            .write_file("stable.txt", "stable\n")
            .write_file("changed.txt", "first\n")
            .commit();

        let base = fixture.open(fixture.root()).head().unwrap().unwrap();

        fixture.write_file("changed.txt", "second\n").commit();

        (fixture, base)
    })
}
