use std::borrow::Cow;
use std::path::Path;
use std::time::SystemTime;

use anyhow::{Context, Result};
use reman_es_core::{Command, Package};
use reman_http::{AuthorizedClient, HttpClient};
use reman_pm_core::{PublishPlan, PublishStep, Registry, UploadFailure};

use crate::CargoHome;

pub struct CratesIndex {
    url: Cow<'static, str>,
}

impl CratesIndex {
    pub const CRATES_IO: CratesIndex = CratesIndex {
        url: Cow::Borrowed("https://index.crates.io"),
    };
    /// A separate target prevents Cargo from reusing stale build outputs during publication.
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

    fn token_origins(&self) -> Vec<String> {
        vec!["https://crates.io".to_owned()]
    }

    fn authorization(&self) -> &str {
        "{token}"
    }

    /// The sparse index is public.
    fn has_version(
        &self,
        http: &HttpClient,
        _client: &dyn AuthorizedClient,
        name: &str,
        version: &str,
    ) -> Result<bool> {
        let url = format!("{}/{}", self.url, Self::file_path(name));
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

    fn classify_failure(&self, output: &str) -> UploadFailure {
        match Self::parse_retry_time(output) {
            Some(time) => UploadFailure::RateLimit(time),
            None => UploadFailure::Other,
        }
    }
}

impl CratesIndex {
    pub fn create_publish_plan(
        root: &Path,
        cargo_home: &CargoHome,
        workspace: &Path,
        packages: &[&Package],
    ) -> Result<PublishPlan> {
        let mut command = Command::new("cargo", workspace.to_owned())
            .environment("CARGO_TARGET_DIR", Self::PUBLISH_TARGET)
            .arguments(["publish", "--locked"]);

        for package in packages {
            command = command.arguments(["--package", &package.name]);
        }

        let mut removals = cargo_home.find_registry_sources(packages)?;

        removals.push(root.join(workspace).join(Self::PUBLISH_TARGET));

        Ok(PublishPlan {
            removals,
            files: Vec::new(),
            steps: vec![PublishStep {
                packages: packages
                    .iter()
                    .map(|package| package.name.clone())
                    .collect(),
                commands: vec![command],
            }],
        })
    }

    fn parse_retry_time(stderr: &str) -> Option<SystemTime> {
        let text = stderr.split_whitespace().collect::<Vec<_>>().join(" ");
        let (_, status_text) = text.split_once("429 Too Many Requests")?;
        let (_, date_text) = status_text.split_once("try again after ")?;
        let date_end = date_text.find(" GMT")? + " GMT".len();
        let retry_time = jiff::fmt::rfc2822::parse(&date_text[..date_end]).ok()?;

        Some(retry_time.timestamp().into())
    }
}
