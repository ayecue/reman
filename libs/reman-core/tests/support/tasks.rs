use reman_core::repository::Repository;
use reman_core::tasks::{Mode, Step};

use super::RepositoryFixture;

const ROOT_TASKS: &str = r#"
[tasks.names]
suite = "lint"
run = "names"

[tasks.padding]
suite = "lint"
fix = "padding --fix"
after = ["rustfmt"]

[languages.rust]
select = { all = "--workspace", each = "-p {name}" }

[languages.rust.tasks.rustfmt]
suite = "lint"
run = "fmt {packages} --check"
fix = "fmt {packages}"
select = { all = "--all", each = "-p {name}" }

[languages.rust.tasks.unit]
suite = "unit"
run = "nextest {packages}"

[languages.rust.tasks.build]
suite = "build"
run = "build {packages}"
after = ["bindings"]

[languages.rust.tasks.bindings]
suite = "generate"
run = "bindings {packages}"

[languages.rust.tasks.clippy]
enabled = false

[languages.rust.tasks.doc]
enabled = false

[languages.rust.tasks.integration]
enabled = false
"#;

pub fn create_workspace() -> RepositoryFixture {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("reman.toml", &format!("{}{ROOT_TASKS}", super::ROOT_FILE))
        .write_cargo_workspace("rs")
        .write_crate("rs", "core", &[], Some("library"))
        .write_crate("rs", "other", &[], Some("library"))
        .write_crate("rs", "app", &["core"], None)
        .write_file("rs/app/reman.toml", "[project]\nkind = \"app\"\n\n[tasks.browser]\nsuite = \"unit\"\nrun = \"browser tests\"\n")
        .write_release_record()
        .commit();

    fixture
}

/// Workspace `a` needs `c`, and `b` and `c` need each other; `a` sorts first by path.
pub fn create_cyclic_workspaces() -> RepositoryFixture {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("reman.toml", &format!("{}{ROOT_TASKS}", super::ROOT_FILE))
        .write_cargo_workspace("a")
        .write_cargo_workspace("b")
        .write_cargo_workspace("c")
        .write_file(
            "a/app/Cargo.toml",
            "[package]\nname = \"app\"\nversion.workspace = true\nedition = \"2024\"\n\n[dependencies]\nlower = { path = \"../../c/lower\" }\n",
        )
        .write_file("a/app/src/lib.rs", "")
        .write_file(
            "b/upper/Cargo.toml",
            "[package]\nname = \"upper\"\nversion.workspace = true\nedition = \"2024\"\n\n[dependencies]\nlower = { path = \"../../c/lower\" }\n",
        )
        .write_file("b/upper/src/lib.rs", "")
        .write_file(
            "c/lower/Cargo.toml",
            "[package]\nname = \"lower\"\nversion.workspace = true\nedition = \"2024\"\n\n[dev-dependencies]\nupper = { path = \"../../b/upper\" }\n",
        )
        .write_file("c/lower/src/lib.rs", "")
        .write_release_record()
        .commit();

    fixture
}

pub fn create_step(label: &str, command: &str) -> Step {
    RepositoryFixture::create_step(label, command)
}

pub fn select_commands(
    repository: &Repository,
    mode: Mode,
    suites: &[&str],
    changes: Option<&[&str]>,
) -> Vec<String> {
    RepositoryFixture::select_commands(repository, mode, suites, changes)
}
