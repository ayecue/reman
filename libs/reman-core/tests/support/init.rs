use reman_core::config::Kind;
use reman_core::init::InitOptions;

use super::RepositoryFixture;

pub fn create_workspace() -> RepositoryFixture {
    let fixture = RepositoryFixture::new();

    fixture
        .write_file(
            "rs/Cargo.toml",
            "[workspace]\nmembers = [\"*\"]\n\n[workspace.package]\nversion = \"0.1.0\"\n",
        )
        .write_crate("rs", "core", &[], None)
        .write_crate("rs", "cli", &["core"], None)
        .write_file("rs/cli/src/main.rs", "fn main() {}\n")
        .write_file(
            "rs/helpers/Cargo.toml",
            "[package]\nname = \"helpers\"\nversion = \"0.1.0\"\npublish = false\n",
        )
        .write_file("rs/helpers/src/lib.rs", "")
        .write_crate("rs", "fixtures", &[], None);

    fixture
}

pub fn create_options(dev: &[&str], kinds: &[(Kind, &str)]) -> InitOptions {
    RepositoryFixture::create_init_options(dev, kinds)
}
