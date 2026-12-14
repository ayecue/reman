use std::path::Path;

pub use reman_test_support::RepositoryFixture;
use tempfile::TempDir;

pub struct DotnetFolder {
    dir: TempDir,
}

impl DotnetFolder {
    pub fn new() -> Self {
        DotnetFolder {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn write_project(self, path: &str, properties: &str) -> Self {
        let path = self.dir.path().join(path);

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            format!("<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup>{properties}</PropertyGroup></Project>"),
        )
        .unwrap();

        self
    }
}
