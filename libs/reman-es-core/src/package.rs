use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub path: PathBuf,
    pub version: Option<String>,
    /// Every package in the group releases at one version.
    pub version_group: Option<String>,
    pub dependencies: Vec<Dependency>,
    pub references: Vec<Reference>,
    pub is_private: bool,
    pub binary: bool,
    pub library: bool,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Scope {
    Normal,
    Dev,
}

#[derive(Clone, Debug)]
pub struct Dependency {
    pub target: Target,
    pub scope: Scope,
}

#[derive(Clone, Debug)]
pub enum Target {
    Path(PathBuf),
    Name(String),
}

#[derive(Clone, Debug)]
pub struct Reference {
    pub path: PathBuf,
    pub scope: Scope,
    pub source: PathBuf,
}

pub struct VersionChange<'a> {
    pub package: &'a Package,
    pub previous: &'a str,
    pub version: &'a str,
    pub workspaces: &'a [PathBuf],
}
