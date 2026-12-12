use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use reman_es_core::{Ecosystem, PathExt};
use reman_pm_core::PackageManager;

use crate::plugin::Plugin;

/// Ecosystems compare by name.
#[derive(Clone)]
pub struct Language(Arc<dyn Ecosystem>);

pub struct LanguageRegistry {
    ecosystems: Vec<Language>,
    package_managers: Vec<Arc<dyn PackageManager>>,
    build_folders: Vec<String>,
}

impl Language {
    pub fn new(ecosystem: Arc<dyn Ecosystem>) -> Self {
        Language(ecosystem)
    }
}

impl LanguageRegistry {
    pub fn new(
        ecosystems: Vec<Arc<dyn Ecosystem>>,
        package_managers: Vec<Arc<dyn PackageManager>>,
    ) -> Result<Self> {
        let ecosystems = ecosystems.into_iter().map(Language).collect::<Vec<_>>();

        for (index, language) in ecosystems.iter().enumerate() {
            if ecosystems[..index].contains(language) {
                bail!("the ecosystem {language} is registered twice");
            }
        }

        for (index, manager) in package_managers.iter().enumerate() {
            if !ecosystems
                .iter()
                .any(|language| language.name() == manager.ecosystem())
            {
                bail!(
                    "the package manager {} needs the ecosystem {}",
                    manager.name(),
                    manager.ecosystem()
                );
            }

            if package_managers[..index].iter().any(|other| {
                other.ecosystem() == manager.ecosystem() && other.name() == manager.name()
            }) {
                bail!("the package manager {} is registered twice", manager.name());
            }
        }

        let mut build_folders = package_managers
            .iter()
            .flat_map(|manager| manager.build_folders())
            .collect::<Vec<_>>();

        build_folders.sort_unstable();
        build_folders.dedup();

        Ok(LanguageRegistry {
            ecosystems,
            package_managers,
            build_folders,
        })
    }

    pub fn extend(&self, plugin: Plugin) -> Result<Self> {
        Self::new(
            self.ecosystems
                .iter()
                .map(|language| Arc::clone(&language.0))
                .chain(plugin.ecosystems)
                .collect(),
            self.package_managers
                .iter()
                .cloned()
                .chain(plugin.package_managers)
                .collect(),
        )
    }

    pub fn all(&self) -> &[Language] {
        &self.ecosystems
    }

    pub fn package_managers(&self) -> &[Arc<dyn PackageManager>] {
        &self.package_managers
    }

    /// Matches an ecosystem name or prefix, such as `rust` or `rs`.
    pub fn find(&self, text: &str) -> Result<Language> {
        self.ecosystems
            .iter()
            .find(|language| language.name() == text || language.prefix() == text)
            .cloned()
            .with_context(|| {
                let names = self
                    .ecosystems
                    .iter()
                    .map(|language| language.name())
                    .collect::<Vec<_>>();

                format!("unknown language `{text}`: {}", names.join(", "))
            })
    }

    pub fn build_folders(&self) -> &[String] {
        &self.build_folders
    }

    pub fn package_managers_of<'a>(
        &'a self,
        language: &'a Language,
    ) -> impl Iterator<Item = &'a Arc<dyn PackageManager>> + 'a {
        self.package_managers
            .iter()
            .filter(|manager| manager.ecosystem() == language.name())
    }

    /// The configured package manager, the only registered one, or the one the workspace's files name.
    pub fn select_package_manager(
        &self,
        language: &Language,
        setting: Option<&str>,
        root: &Path,
        workspace: &Path,
    ) -> Result<Option<Arc<dyn PackageManager>>> {
        let managers = self.package_managers_of(language).collect::<Vec<_>>();
        let names = || {
            managers
                .iter()
                .map(|manager| manager.name())
                .collect::<Vec<_>>()
                .join(", ")
        };

        if language.discovery().is_some() {
            if let Some(name) = setting {
                bail!(
                    "{language} finds its own packages: `package-manager = \"{name}\"` names none"
                );
            }

            return Ok(None);
        }

        if let Some(name) = setting {
            return managers
                .iter()
                .find(|manager| manager.name() == name)
                .map(|manager| Some(Arc::clone(manager)))
                .with_context(|| {
                    format!(
                        "unknown package manager `{name}` of {language}: {}",
                        names()
                    )
                });
        }

        let mut matches = Vec::new();

        if let [manager] = managers.as_slice() {
            matches.push(*manager);
        } else {
            for manager in &managers {
                if manager.detect(root, workspace).with_context(|| {
                    format!("detecting {} in {}", manager.name(), workspace.to_slash())
                })? {
                    matches.push(*manager);
                }
            }
        }

        match matches.as_slice() {
            [manager] => Ok(Some(Arc::clone(manager))),
            [] if managers.is_empty() => bail!("{language} has no registered package manager"),
            [] => bail!(
                "no package manager of {language} detected in {}: set `package-manager` in [languages.{language}] ({})",
                workspace.to_slash(),
                names()
            ),
            _ => bail!(
                "{} is a workspace of both {}: set `package-manager` in [languages.{language}]",
                workspace.to_slash(),
                matches
                    .iter()
                    .map(|manager| manager.name())
                    .collect::<Vec<_>>()
                    .join(" and ")
            ),
        }
    }
}

impl Deref for Language {
    type Target = dyn Ecosystem;

    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

impl PartialEq for Language {
    fn eq(&self, other: &Self) -> bool {
        self.name() == other.name()
    }
}

impl Eq for Language {}

impl PartialOrd for Language {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Language {
    fn cmp(&self, other: &Self) -> Ordering {
        self.name().cmp(other.name())
    }
}

impl Hash for Language {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.name().hash(state);
    }
}

impl fmt::Debug for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
