use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use reman_es_core::{FileEditor, FileTree};

use super::RepositoryFixture;

pub const WORKSPACE: &str = r#"
[workspace]
members = ["*"]

[workspace.package]
version = "0.1.0"

[workspace.dependencies]
core = { path = "core", version = "0.1.0" }
left = { path = "left", version = "=0.1.0" }
right = { version = "^0.1.0", path = "right" }
app = { path = "app", version = "0.1" }
"#;

pub const LOCK: &str = "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = [\n \"left\",\n \"right\",\n]\n\n[[package]]\nname = \"core\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"left\"\nversion = \"0.1.0\"\ndependencies = [\n \"core\",\n]\n\n[[package]]\nname = \"right\"\nversion = \"0.1.0\"\ndependencies = [\n \"core\",\n]\n\n[[package]]\nname = \"tests\"\nversion = \"0.1.0\"\n";

pub fn create_version_group_workspace() -> RepositoryFixture {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file("rs/Cargo.toml", WORKSPACE)
        .write_file("rs/reman.toml", "[workspace]\nlanguage = \"rust\"\n")
        .write_file("rs/Cargo.lock", LOCK);
    write_version_group_crate(&fixture, "core", &[], true);
    write_version_group_crate(&fixture, "left", &["core"], true);
    write_version_group_crate(&fixture, "right", &["core"], true);
    write_version_group_crate(&fixture, "app", &["left", "right"], true);
    write_version_group_crate(&fixture, "tests", &["app"], false);
    fixture.write_release_record().commit();

    fixture
}

pub fn write_version_group_crate(
    fixture: &RepositoryFixture,
    name: &str,
    dependencies: &[&str],
    is_project: bool,
) {
    let dependencies = dependencies
        .iter()
        .map(|dependency| format!("{dependency}.workspace = true\n"))
        .collect::<String>();

    fixture
        .write_file(
            &format!("rs/{name}/Cargo.toml"),
            &format!(
                "[package]\nname = \"{name}\"\nversion.workspace = true\nedition = \"2024\"\n\n[dependencies]\n{dependencies}"
            ),
        )
        .write_file(&format!("rs/{name}/src/lib.rs"), "");

    if is_project {
        fixture
            .write_file(
                &format!("rs/{name}/reman.toml"),
                "[project]\nkind = \"library\"\n",
            )
            .write_file(&format!("rs/{name}/CHANGELOG.md"), &format!("# {name}\n"));
    }
}

pub struct WriteCounter<'a> {
    pub root: &'a Path,
    pub file_contents: BTreeMap<PathBuf, String>,
    pub write_counts: BTreeMap<PathBuf, usize>,
}

impl<'a> WriteCounter<'a> {
    pub fn new(root: &'a Path) -> Self {
        WriteCounter {
            root,
            file_contents: BTreeMap::new(),
            write_counts: BTreeMap::new(),
        }
    }
}

impl FileEditor for WriteCounter<'_> {
    fn tree(&self) -> FileTree<'_> {
        FileTree::new(self.root, &[])
    }

    fn read(&self, path: &Path) -> anyhow::Result<Option<String>> {
        if let Some(text) = self.file_contents.get(path) {
            return Ok(Some(text.clone()));
        }

        Ok(std::fs::read_to_string(self.root.join(path)).ok())
    }

    fn write(&mut self, path: &Path, text: String) {
        *self.write_counts.entry(path.to_owned()).or_default() += 1;
        self.file_contents.insert(path.to_owned(), text);
    }
}
