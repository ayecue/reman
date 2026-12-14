use super::RepositoryFixture;

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

pub fn create_lock_text(packages: &[(&str, &str, &[&str])]) -> String {
    let mut text = "version = 4\n\n[[package]]\nname = \"core\"\nversion = \"0.1.0\"\n".to_owned();

    for (name, version, dependencies) in packages {
        let dependencies: String = dependencies
            .iter()
            .map(|dependency| format!(" \"{dependency}\",\n"))
            .collect();

        text.push_str(&format!(
            "\n[[package]]\nname = \"{name}\"\nversion = \"{version}\"\nsource = \"{CRATES_IO}\"\n"
        ));

        if !dependencies.is_empty() {
            text.push_str(&format!("dependencies = [\n{dependencies}]\n"));
        }
    }

    text
}

pub fn create_two_workspaces(a_lock: &str, b_lock: &str) -> RepositoryFixture {
    let fixture = RepositoryFixture::new();

    fixture
        .write_cargo_workspace("a")
        .write_crate("a", "core", &[], Some("library"))
        .write_file("a/Cargo.lock", a_lock)
        .write_cargo_workspace("b")
        .write_crate("b", "tool", &[], Some("library"))
        .write_file("b/Cargo.lock", b_lock)
        .commit();

    fixture
}
