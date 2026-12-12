use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct PluginManifest {
    pub format: u32,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub ecosystems: Vec<String>,
    #[serde(default)]
    pub package_managers: Vec<String>,
    pub binaries: BTreeMap<String, PluginBinary>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginBinary {
    pub url: String,
    /// 64 lowercase hexadecimal digits.
    pub sha256: String,
}

impl PluginManifest {
    pub const FILE_NAME: &str = "reman-plugin.json";
    pub const FORMAT: u32 = 1;

    pub fn parse(text: &str) -> Result<Self> {
        let manifest: PluginManifest = serde_json::from_str(text)?;

        if manifest.format != Self::FORMAT {
            bail!(
                "format {} is unknown to this reman, which reads format {}",
                manifest.format,
                Self::FORMAT
            );
        }

        semver::Version::parse(&manifest.version)
            .with_context(|| format!("`{}` is not a semver version", manifest.version))?;

        if manifest.binaries.is_empty() {
            bail!("lists no binaries");
        }

        for (target, binary) in &manifest.binaries {
            binary
                .check()
                .with_context(|| format!("the binary for {target}"))?;
        }

        Ok(manifest)
    }

    pub fn render(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }
}

impl PluginBinary {
    pub fn check(&self) -> Result<()> {
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            bail!("`{}` is not a lowercase hexadecimal SHA-256", self.sha256);
        }

        Self::check_url(&self.url)?;
        self.file_name()?;

        Ok(())
    }

    pub fn check_url(url: &str) -> Result<()> {
        if url.starts_with("https://") {
            return Ok(());
        }

        let Some(address) = url.strip_prefix("http://") else {
            bail!("`{url}` is not an HTTPS URL");
        };
        let authority = address.split('/').next().unwrap_or_default();
        let host = match authority.strip_prefix('[') {
            Some(ipv6) => ipv6.split(']').next().unwrap_or_default(),
            None => authority.split(':').next().unwrap_or_default(),
        };

        if !matches!(host, "localhost" | "127.0.0.1" | "::1") {
            bail!("`{url}` is not an HTTPS URL; HTTP is for the local host only");
        }

        Ok(())
    }

    pub fn file_name(&self) -> Result<&str> {
        let path = self.url.split(['?', '#']).next().unwrap_or_default();
        let name = path.rsplit('/').next().unwrap_or_default();

        if name.is_empty() || name == "." || name == ".." || name.contains('\\') {
            bail!("`{}` names no file", self.url);
        }

        Ok(name)
    }
}
