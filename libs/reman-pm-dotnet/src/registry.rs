use std::borrow::Cow;

use anyhow::{Context, Result, bail};
use reman_http::{AuthorizedClient, HttpClient};
use reman_pm_core::{Registry, UploadFailure};

/// Version lookups are public; only `dotnet nuget push` uses the key.
pub struct NuGetRegistry {
    flat_container: Cow<'static, str>,
}

impl NuGetRegistry {
    pub const KEY_VARIABLE: &str = "NUGET_API_KEY";
    pub const NAME: &str = "nuget";
    pub const NUGET_ORG: NuGetRegistry = NuGetRegistry {
        flat_container: Cow::Borrowed("https://api.nuget.org/v3-flatcontainer"),
    };
    const RESPONSE_BYTE_LIMIT: u64 = 16 << 20;
    pub const SOURCE: &str = "https://api.nuget.org/v3/index.json";

    pub fn new(flat_container: &str) -> Self {
        NuGetRegistry {
            flat_container: Cow::Owned(flat_container.trim_end_matches('/').to_owned()),
        }
    }
}

impl Registry for NuGetRegistry {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn token_variables(&self) -> &[&str] {
        &[Self::KEY_VARIABLE]
    }

    fn token_origins(&self) -> Vec<String> {
        Vec::new()
    }

    fn authorization(&self) -> &str {
        "{token}"
    }

    /// A package nuget.org still validates counts as absent; `--skip-duplicate` accepts pushing it again.
    fn has_version(
        &self,
        http: &HttpClient,
        _client: &dyn AuthorizedClient,
        name: &str,
        version: &str,
    ) -> Result<bool> {
        let url = format!("{}/{}/index.json", self.flat_container, name.to_lowercase());
        let Some(bytes) = http.get(&url, Self::RESPONSE_BYTE_LIMIT)? else {
            return Ok(false);
        };
        let index: serde_json::Value =
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {url}"))?;
        let Some(versions) = index.get("versions").and_then(serde_json::Value::as_array) else {
            bail!("{url} lists no versions");
        };
        let version = version.to_lowercase();

        Ok(versions
            .iter()
            .any(|entry| entry.as_str() == Some(version.as_str())))
    }

    fn classify_failure(&self, output: &str) -> UploadFailure {
        let text = output.split_whitespace().collect::<Vec<_>>().join(" ");

        if text.contains("409") && text.contains("already exists") {
            UploadFailure::Duplicate
        } else {
            UploadFailure::Other
        }
    }
}
