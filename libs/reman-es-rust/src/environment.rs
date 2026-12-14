use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result};
use indexmap::IndexMap;
use regex::Regex;
use reman_es_core::{FileTree, PathExt, Reference, Scope};

#[derive(Debug, Default)]
pub struct CargoEnvironment {
    pub relative_folders: IndexMap<String, PathBuf>,
}

impl CargoEnvironment {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(".cargo").join("config.toml");

        if !path.exists() {
            return Ok(CargoEnvironment::default());
        }

        let text = std::fs::read_to_string(&path)?;
        let table: toml::Table =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        let mut relative_folders = IndexMap::new();

        for (name, value) in table
            .get("env")
            .and_then(toml::Value::as_table)
            .into_iter()
            .flatten()
        {
            let Some(entry) = value.as_table() else {
                continue;
            };
            let relative = entry.get("relative").and_then(toml::Value::as_bool) == Some(true);

            if let (true, Some(folder)) =
                (relative, entry.get("value").and_then(toml::Value::as_str))
            {
                relative_folders.insert(name.clone(), Path::new(folder).normalize());
            }
        }

        Ok(CargoEnvironment { relative_folders })
    }

    pub fn find_source_references(
        &self,
        tree: &FileTree<'_>,
        member: &Path,
    ) -> Result<Vec<Reference>> {
        if self.relative_folders.is_empty() {
            return Ok(Vec::new());
        }

        let sources = tree.files(member, |path| {
            path.extension().is_some_and(|extension| extension == "rs")
        });
        let mut references = Vec::new();

        for file in sources {
            let inside = file.strip_prefix(member).unwrap_or(&file);
            let scope = if inside.starts_with("src") || inside == Path::new("build.rs") {
                Scope::Normal
            } else {
                Scope::Dev
            };
            let text = std::fs::read_to_string(tree.root().join(&file))?;

            references.extend(self.collect_references(&text, scope, &file));
        }

        Ok(references)
    }

    fn collect_references(&self, text: &str, scope: Scope, source: &Path) -> Vec<Reference> {
        static MACRO_PATH: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#""\$([A-Z][A-Z0-9_]*)/([^"]*)""#).unwrap());
        static ENV: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"(?:env!|var_os|var)\(\s*"([A-Z][A-Z0-9_]*)"\s*\)(?:\s*,\s*"/?([^"]*)")?"#)
                .unwrap()
        });

        let mut references = Vec::new();
        let mut push = |name: &str, tail: &str| {
            if let Some(folder) = self.relative_folders.get(name) {
                references.push(Reference {
                    path: folder.join(tail).normalize(),
                    scope,
                    source: source.to_owned(),
                });
            }
        };

        for captures in MACRO_PATH.captures_iter(text) {
            push(&captures[1], &captures[2]);
        }

        for captures in ENV.captures_iter(text) {
            push(
                &captures[1],
                captures.get(2).map_or("", |tail| tail.as_str()),
            );
        }

        references
    }
}
