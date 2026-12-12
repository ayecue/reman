use std::borrow::Cow;
use std::path::Path;
use std::time::SystemTime;

use anyhow::{Context, Result};
use reman_es_core::Package;
use reman_pm_core::{HttpClient, PublishCommand, Registry};

use crate::CargoHome;

pub struct CratesIndex {
    url: Cow<'static, str>,
}

impl CratesIndex {
    pub const CRATES_IO: CratesIndex = CratesIndex {
        url: Cow::Borrowed("https://index.crates.io"),
    };
    /// Relative to the workspace folder, which `cargo publish` runs in.
    const PUBLISH_TARGET: &str = "target/publish";
    const RESPONSE_BYTE_LIMIT: u64 = 64 << 20;

    pub fn new(url: &str) -> Self {
        CratesIndex {
            url: Cow::Owned(url.trim_end_matches('/').to_owned()),
        }
    }

    /// `1/a`, `2/ab`, `3/a/abc`, else `ab/cd/abcd…`, in lowercase.
    pub fn file_path(name: &str) -> String {
        let name = name.to_lowercase();

        match name.len() {
            0..=2 => format!("{}/{name}", name.len()),
            3 => format!("3/{}/{name}", &name[..1]),
            _ => format!("{}/{}/{name}", &name[..2], &name[2..4]),
        }
    }
}

impl Registry for CratesIndex {
    fn name(&self) -> &str {
        if self.url == Self::CRATES_IO.url {
            "crates.io"
        } else {
            &self.url
        }
    }

    fn token_variables(&self) -> &[&str] {
        &["CARGO_REGISTRY_TOKEN"]
    }

    fn has_version(&self, http: &HttpClient, package: &Package, version: &str) -> Result<bool> {
        let url = format!("{}/{}", self.url, Self::file_path(&package.name));
        let Some(response_bytes) = http.get(&url, Self::RESPONSE_BYTE_LIMIT)? else {
            return Ok(false);
        };
        let index =
            String::from_utf8(response_bytes).with_context(|| format!("{url} is no UTF-8"))?;

        for line in index.lines().filter(|line| !line.trim().is_empty()) {
            let index_entry: serde_json::Value =
                serde_json::from_str(line).with_context(|| format!("an entry of {url}"))?;

            if index_entry.get("vers").and_then(serde_json::Value::as_str) == Some(version) {
                return Ok(true);
            }
        }

        Ok(false)
    }

    /// Builds in a target folder of its own, so no earlier build of the packages stands in for their current sources.
    fn publish_command(&self, packages: &[&Package]) -> PublishCommand {
        let mut arguments = ["cargo", "publish", "--locked"].map(str::to_owned).to_vec();

        for package in packages {
            arguments.push("--package".to_owned());
            arguments.push(package.name.clone());
        }

        PublishCommand {
            arguments,
            variables: vec![(
                "CARGO_TARGET_DIR".to_owned(),
                Self::PUBLISH_TARGET.to_owned(),
            )],
        }
    }

    /// `cargo publish` verifies the packages against a local registry: without the unpacked sources and builds of an
    /// earlier run, it compiles the current ones.
    fn prepare_publish(&self, workspace: &Path, packages: &[&Package]) -> Result<()> {
        CargoHome::find()?.remove_unpacked_crates(packages)?;

        let target = workspace.join(Self::PUBLISH_TARGET);

        if target.exists() {
            std::fs::remove_dir_all(&target)
                .with_context(|| format!("removing {}", target.display()))?;
        }

        Ok(())
    }

    /// crates.io accepts a burst of new crates, then one per period (https://crates.io/docs/rate-limits); past it,
    /// `cargo publish` stops with `429 Too Many Requests … Please try again after <RFC 1123 date> GMT`.
    fn retry_time(&self, stderr: &str) -> Option<SystemTime> {
        let text = stderr.split_whitespace().collect::<Vec<_>>().join(" ");
        let (_, status_text) = text.split_once("429 Too Many Requests")?;
        let (_, date_text) = status_text.split_once("try again after ")?;
        let date_end = date_text.find(" GMT")? + " GMT".len();
        let time = jiff::fmt::rfc2822::parse(&date_text[..date_end]).ok()?;

        Some(time.timestamp().into())
    }
}
