use std::path::PathBuf;

use reman_es_core::{PathExt, SlashPath};

#[rustfmt::skip]
#[path = "generated/reman_worker_client.rs"]
pub mod client;

#[rustfmt::skip]
#[path = "generated/reman_worker_provider.rs"]
pub mod provider;

pub struct VersionChangeRecord {
    pub package: reman_es_core::Package,
    pub previous: String,
    pub version: String,
    pub workspaces: Vec<PathBuf>,
}

impl VersionChangeRecord {
    pub fn as_change(&self) -> reman_es_core::VersionChange<'_> {
        reman_es_core::VersionChange {
            package: &self.package,
            previous: &self.previous,
            version: &self.version,
            workspaces: &self.workspaces,
        }
    }
}

macro_rules! conversions {
    ($module:ident) => {
        impl $module::Package {
            pub fn from_package(package: &reman_es_core::Package) -> Self {
                $module::Package {
                    name: package.name.clone(),
                    path: package.path.to_slash(),
                    version: package.version.clone(),
                    version_group: package.version_group.clone(),
                    dependencies: package
                        .dependencies
                        .iter()
                        .map(|dependency| $module::Dependency {
                            target: match &dependency.target {
                                reman_es_core::Target::Path(path) => $module::Target::Path {
                                    path: path.to_slash(),
                                },
                                reman_es_core::Target::Name(name) => {
                                    $module::Target::Name { name: name.clone() }
                                }
                            },
                            scope: $module::Scope::from_scope(dependency.scope),
                        })
                        .collect(),
                    references: package
                        .references
                        .iter()
                        .map(|reference| $module::Reference {
                            path: reference.path.to_slash(),
                            scope: $module::Scope::from_scope(reference.scope),
                            source: reference.source.to_slash(),
                        })
                        .collect(),
                    is_private: package.is_private,
                    binary: package.binary,
                    library: package.library,
                }
            }

            pub fn into_package(self) -> reman_es_core::Package {
                reman_es_core::Package {
                    name: self.name,
                    path: self.path.to_native_path(),
                    version: self.version,
                    version_group: self.version_group,
                    dependencies: self
                        .dependencies
                        .into_iter()
                        .map(|dependency| reman_es_core::Dependency {
                            target: match dependency.target {
                                $module::Target::Path { path } => {
                                    reman_es_core::Target::Path(path.to_native_path())
                                }
                                $module::Target::Name { name } => reman_es_core::Target::Name(name),
                            },
                            scope: dependency.scope.into_scope(),
                        })
                        .collect(),
                    references: self
                        .references
                        .into_iter()
                        .map(|reference| reman_es_core::Reference {
                            path: reference.path.to_native_path(),
                            scope: reference.scope.into_scope(),
                            source: reference.source.to_native_path(),
                        })
                        .collect(),
                    is_private: self.is_private,
                    binary: self.binary,
                    library: self.library,
                }
            }
        }

        impl $module::Scope {
            pub fn from_scope(scope: reman_es_core::Scope) -> Self {
                match scope {
                    reman_es_core::Scope::Normal => $module::Scope::Normal,
                    reman_es_core::Scope::Dev => $module::Scope::Dev,
                }
            }

            pub fn into_scope(self) -> reman_es_core::Scope {
                match self {
                    $module::Scope::Normal => reman_es_core::Scope::Normal,
                    $module::Scope::Dev => reman_es_core::Scope::Dev,
                }
            }
        }

        impl $module::VersionSource {
            pub fn from_source(source: reman_es_core::VersionSource) -> Self {
                match source {
                    reman_es_core::VersionSource::Manifest => $module::VersionSource::Manifest,
                    reman_es_core::VersionSource::History => $module::VersionSource::History,
                }
            }

            pub fn into_source(self) -> reman_es_core::VersionSource {
                match self {
                    $module::VersionSource::Manifest => reman_es_core::VersionSource::Manifest,
                    $module::VersionSource::History => reman_es_core::VersionSource::History,
                }
            }
        }

        impl $module::VersionChange {
            pub fn from_change(change: &reman_es_core::VersionChange<'_>) -> Self {
                $module::VersionChange {
                    package: $module::Package::from_package(change.package),
                    previous: change.previous.to_owned(),
                    version: change.version.to_owned(),
                    workspaces: change
                        .workspaces
                        .iter()
                        .map(|workspace| workspace.to_slash())
                        .collect(),
                }
            }

            pub fn into_record(self) -> VersionChangeRecord {
                VersionChangeRecord {
                    package: self.package.into_package(),
                    previous: self.previous,
                    version: self.version,
                    workspaces: self
                        .workspaces
                        .iter()
                        .map(|workspace| workspace.to_native_path())
                        .collect(),
                }
            }
        }

        impl $module::LockChange {
            pub fn from_change(change: &reman_pm_core::LockChange) -> Self {
                match change {
                    reman_pm_core::LockChange::Folder(path) => $module::LockChange::Folder {
                        path: path.to_slash(),
                    },
                    reman_pm_core::LockChange::Package(name) => {
                        $module::LockChange::Package { name: name.clone() }
                    }
                }
            }

            pub fn into_change(self) -> reman_pm_core::LockChange {
                match self {
                    $module::LockChange::Folder { path } => {
                        reman_pm_core::LockChange::Folder(path.to_native_path())
                    }
                    $module::LockChange::Package { name } => {
                        reman_pm_core::LockChange::Package(name)
                    }
                }
            }
        }

        impl $module::RegistryPackage {
            pub fn from_package(package: &reman_pm_core::RegistryPackage) -> Self {
                $module::RegistryPackage {
                    name: package.name.clone(),
                    version: package.version.to_string(),
                }
            }

            pub fn into_package(self) -> Result<reman_pm_core::RegistryPackage, semver::Error> {
                Ok(reman_pm_core::RegistryPackage {
                    name: self.name,
                    version: semver::Version::parse(&self.version)?,
                })
            }
        }
    };
}

conversions!(client);
conversions!(provider);
