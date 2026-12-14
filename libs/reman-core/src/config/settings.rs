use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use reman_es_core::PathExt;

use super::{Kind, ProjectDefaultTable, ProjectTable};

#[derive(Clone, Debug)]
pub struct Setting<T> {
    pub value: T,
    pub origin: SettingOrigin,
}

#[derive(Clone, Debug)]
pub enum SettingOrigin {
    Default,
    File(PathBuf),
}

#[derive(Clone, Debug)]
pub struct ProjectSettings {
    pub kind: Kind,
    pub release: bool,
    pub latest: bool,
    pub tag: Option<String>,
    pub uses: Vec<String>,
    pub changelog: Setting<String>,
    pub skip: Setting<Vec<String>>,
    pub assets: Vec<String>,
    pub prebuilt: bool,
    pub origin: PathBuf,
}

#[derive(Clone, Debug)]
pub struct ProjectDefaults {
    pub changelog: Setting<String>,
    pub skip: Setting<Vec<String>>,
}

impl ProjectDefaults {
    const CHANGELOG: &str = "CHANGELOG.md";

    pub fn create_root_defaults() -> Self {
        ProjectDefaults {
            changelog: Setting {
                value: Self::CHANGELOG.to_owned(),
                origin: SettingOrigin::Default,
            },
            skip: Setting {
                value: Vec::new(),
                origin: SettingOrigin::Default,
            },
        }
    }

    pub fn overlay(&self, defaults: Option<&ProjectDefaultTable>, origin: &Path) -> Self {
        let Some(defaults) = defaults else {
            return self.clone();
        };

        ProjectDefaults {
            changelog: match &defaults.changelog {
                Some(value) => Setting {
                    value: value.clone(),
                    origin: SettingOrigin::File(origin.to_owned()),
                },
                None => self.changelog.clone(),
            },
            skip: match &defaults.skip {
                Some(value) => Setting {
                    value: value.clone(),
                    origin: SettingOrigin::File(origin.to_owned()),
                },
                None => self.skip.clone(),
            },
        }
    }

    pub fn resolve_project_settings(
        &self,
        project: &ProjectTable,
        origin: &Path,
    ) -> Result<ProjectSettings> {
        let defaults = self.overlay(
            Some(&ProjectDefaultTable {
                changelog: project.changelog.clone(),
                skip: project.skip.clone(),
            }),
            origin,
        );
        let release = match (project.kind, project.release) {
            (Kind::App, release) => release.unwrap_or(true),
            (_, Some(true)) => bail!(
                "{}: only apps are released (`release = true` on a {})",
                origin.to_slash(),
                project.kind
            ),
            (_, _) => false,
        };

        if project.latest && !release {
            bail!("{}: `latest` needs a released app", origin.to_slash());
        }

        if project.tag.is_some() && !release {
            bail!("{}: `tag` needs a released app", origin.to_slash());
        }

        if !project.assets.is_empty() && !release {
            bail!("{}: `assets` needs a released app", origin.to_slash());
        }

        Ok(ProjectSettings {
            kind: project.kind,
            release,
            latest: project.latest,
            tag: project.tag.clone(),
            uses: project.uses.clone(),
            changelog: defaults.changelog,
            skip: defaults.skip,
            assets: project.assets.clone(),
            prebuilt: project.prebuilt,
            origin: origin.to_owned(),
        })
    }
}

impl std::fmt::Display for SettingOrigin {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SettingOrigin::Default => formatter.write_str("reman's default"),
            SettingOrigin::File(path) => formatter.write_str(&path.to_slash()),
        }
    }
}
