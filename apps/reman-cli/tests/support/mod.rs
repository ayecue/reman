use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

/// A git repository in a temporary folder, in which tests run the `reman` binary.
pub struct GitFixture {
    pub dir: TempDir,
}

pub struct Run {
    pub is_success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl GitFixture {
    /// A Cargo workspace in pull-request versioning: the library `core` and the app `app`, which depends on it,
    /// both at 0.1.0 and recorded, committed on `main`.
    pub fn create_pull_request_workspace() -> Self {
        let fixture = GitFixture {
            dir: tempfile::tempdir().unwrap(),
        };

        fixture.git(&["init", "--quiet", "--initial-branch=main"]);
        fixture
            .write_file(".gitattributes", "* text eol=lf\n")
            .write_file("reman.toml", "[repository]\nversioning = \"pull-request\"\n")
            .write_file(
                "rs/Cargo.toml",
                "[workspace]\nmembers = [\"*\"]\nresolver = \"3\"\n",
            )
            .write_file("rs/reman.toml", "[workspace]\nlanguage = \"rust\"\n")
            .write_crate("core", "library", "")
            .write_crate("app", "app", "core = { path = \"../core\", version = \"0.1.0\" }\n")
            .write_file(
                ".changes/release.toml",
                "date = \"2026-01-01\"\n\n[versions]\n\"rs/app\" = \"0.1.0\"\n\"rs/core\" = \"0.1.0\"\n",
            )
            .commit("Base");

        fixture
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn write_file(&self, path: &str, text: &str) -> &Self {
        let absolute = self.root().join(path);

        std::fs::create_dir_all(absolute.parent().unwrap()).unwrap();
        std::fs::write(absolute, text).unwrap();

        self
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root().join(path)).unwrap()
    }

    pub fn commit(&self, message: &str) -> &Self {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "-m", message]);

        self
    }

    pub fn git(&self, args: &[&str]) -> String {
        let output = self
            .command("git")
            .args(args)
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        String::from_utf8(output.stdout).unwrap()
    }

    pub fn reman(&self, args: &[&str]) -> Run {
        let Output {
            status,
            stdout,
            stderr,
        } = self
            .command(env!("CARGO_BIN_EXE_reman"))
            .args(args)
            .output()
            .unwrap();

        Run {
            is_success: status.success(),
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
        }
    }

    /// Commits a change to `core` with its change file, then the version raise `release prepare` writes.
    pub fn commit_core_change(&self, name: &str) -> &Self {
        self.write_file(&format!("rs/core/src/{name}.rs"), "");

        let change = self.reman(&["change", "rs/core:patch", "-m", name]);

        assert!(change.is_success, "{}", change.stderr);

        self.commit(&format!("Change {name}")).prepare()
    }

    pub fn prepare(&self) -> &Self {
        let prepare = self.reman(&["release", "prepare", "--date", "2026-02-02"]);

        assert!(prepare.is_success, "{}{}", prepare.stdout, prepare.stderr);

        self.commit("Release")
    }

    /// Without the variables git sets for the commands it runs (`git rebase --exec`), which name another repository.
    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);

        command.current_dir(self.root());

        for variable in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_COMMON_DIR",
        ] {
            command.env_remove(variable);
        }

        command
    }

    fn write_crate(&self, name: &str, kind: &str, dependencies: &str) -> &Self {
        self.write_file(
            &format!("rs/{name}/Cargo.toml"),
            &format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n{dependencies}"
            ),
        )
        .write_file(&format!("rs/{name}/src/lib.rs"), "")
        .write_file(
            &format!("rs/{name}/reman.toml"),
            &format!("[project]\nkind = \"{kind}\"\n"),
        )
        .write_file(&format!("rs/{name}/CHANGELOG.md"), &format!("# {name}\n"))
    }
}
