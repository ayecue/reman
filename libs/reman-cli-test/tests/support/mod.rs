use std::path::Path;
use std::process::{Command, Output};
use std::sync::OnceLock;

use reman_test_support::FileServer;
use reman_worker_manager::{Catalog, CatalogFolder, WorkerStore};
use tempfile::TempDir;

pub struct GitFixture {
    pub dir: TempDir,
}

/// The official workers in a catalog on the local host, and the cache folder of the store they install into, shared
/// by the tests of this process.
pub struct WorkerCatalog {
    pub server: FileServer,
    pub cache: TempDir,
}

pub struct RemanOutput {
    pub is_success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl GitFixture {
    pub fn create_pull_request_workspace() -> Self {
        let fixture = GitFixture {
            dir: tempfile::tempdir().unwrap(),
        };

        let catalog = WorkerCatalog::get();

        fixture.git(&["init", "--quiet", "--initial-branch=main"]);
        fixture
            .write_file(".gitattributes", "* text eol=lf\n")
            .write_file(
                "reman.toml",
                &format!(
                    "[catalogs]\nreman = \"{}\"\n\n[repository]\nvcs = \"git\"\nversioning = \"pull-request\"\n",
                    catalog.server.url(Catalog::FILE_NAME)
                ),
            )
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
            .install_workers()
            .commit("Base");

        fixture
    }

    /// A crate at the root of a new repository, whose reman.toml names only the catalog, without reman.lock.
    pub fn create_single_crate() -> Self {
        let fixture = GitFixture {
            dir: tempfile::tempdir().unwrap(),
        };

        fixture.git(&["init", "--quiet", "--initial-branch=main"]);
        fixture
            .write_file(
                "reman.toml",
                &format!(
                    "# The workers' catalog.\n[catalogs]\nreman = \"{}\"\n",
                    WorkerCatalog::get().server.url(Catalog::FILE_NAME)
                ),
            )
            .write_file(
                "Cargo.toml",
                "[package]\nname = \"tool\"\nversion = \"0.2.0\"\nedition = \"2024\"\n",
            )
            .write_file("src/main.rs", "fn main() {}\n")
            .commit("Base");

        fixture
    }

    fn install_workers(&self) -> &Self {
        for command in [&["workers", "update"][..], &["workers", "install"]] {
            let output = self.reman(command);

            assert!(output.is_success, "{}{}", output.stdout, output.stderr);
        }

        self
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

    pub fn reman(&self, args: &[&str]) -> RemanOutput {
        let Output {
            status,
            stdout,
            stderr,
        } = self
            .command(env!("CARGO_BIN_EXE_cli-test-reman"))
            .args(args)
            .envs(WorkerCatalog::get().create_cache_environment())
            .output()
            .unwrap();

        RemanOutput {
            is_success: status.success(),
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
        }
    }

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

    /// `git rebase --exec` sets repository variables that would redirect nested Git commands to the outer repository.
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

impl WorkerCatalog {
    const WORKERS: [(&str, &str); 3] = [
        ("reman-rust", env!("CARGO_BIN_EXE_cli-test-reman-rust")),
        ("reman-git", env!("CARGO_BIN_EXE_cli-test-reman-git")),
        ("reman-github", env!("CARGO_BIN_EXE_cli-test-reman-github")),
    ];

    pub fn get() -> &'static WorkerCatalog {
        static CATALOG: OnceLock<WorkerCatalog> = OnceLock::new();

        CATALOG.get_or_init(Self::create)
    }

    fn create() -> Self {
        let server = FileServer::new();
        let binaries = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let target = WorkerStore::host_target();
        let mut folder = CatalogFolder::open(output.path()).unwrap();

        for (name, binary) in Self::WORKERS {
            let path = binaries.path().join(name);

            std::fs::copy(binary, &path).unwrap();
            folder
                .add(
                    &path,
                    "1.0.0",
                    &target,
                    &server.url(""),
                    &std::env::vars_os().collect::<Vec<_>>(),
                )
                .unwrap();
        }

        for directory_entry in std::fs::read_dir(output.path()).unwrap() {
            let directory_entry = directory_entry.unwrap();

            server.add_file(
                &directory_entry.file_name().to_string_lossy(),
                &std::fs::read(directory_entry.path()).unwrap(),
            );
        }

        WorkerCatalog {
            server,
            cache: tempfile::tempdir().unwrap(),
        }
    }

    pub fn create_cache_environment(&self) -> Vec<(&'static str, &Path)> {
        ["HOME", "XDG_CACHE_HOME", "LOCALAPPDATA"]
            .map(|name| (name, self.cache.path()))
            .to_vec()
    }
}
