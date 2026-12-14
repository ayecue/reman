use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use reman_host_core::{Host, Release, RemoteRepository};
use reman_http::{AuthorizedClient, HttpBody, HttpRequest, HttpResponse};
use serde::Deserialize;
use serde_json::json;

pub struct GitHub;

pub struct GitHubRepository {
    client: Arc<dyn AuthorizedClient>,
    repository: String,
}

#[derive(Deserialize)]
struct TagObject {
    sha: String,
}

#[derive(Deserialize)]
struct ReleaseObject {
    tag_name: String,
    upload_url: String,
    assets: Vec<AssetObject>,
}

#[derive(Deserialize)]
struct AssetObject {
    name: String,
}

impl GitHub {
    const API: &str = "https://api.github.com";
    const HOST: &str = "github.com";
    const TOKEN_VARIABLES: [&str; 2] = ["GITHUB_TOKEN", "GH_TOKEN"];
    const UPLOADS: &str = "https://uploads.github.com";
}

impl Host for GitHub {
    fn name(&self) -> &str {
        "github"
    }

    /// `https://github.com/owner/name.git`, `git@github.com:owner/name.git` or `ssh://git@github.com/owner/name`.
    fn find_repository(&self, remote_url: &str) -> Option<String> {
        let address = remote_url
            .split_once("://")
            .map_or(remote_url, |(_, address)| address);
        let address = address
            .split_once('@')
            .map_or(address, |(_, address)| address);
        let (host, path) = address.split_once(['/', ':'])?;

        (host == Self::HOST).then(|| {
            path.trim_start_matches('/')
                .trim_end_matches(".git")
                .to_owned()
        })
    }

    fn token_variables(&self) -> &[&str] {
        &Self::TOKEN_VARIABLES
    }

    fn token_origins(&self) -> Vec<String> {
        vec![Self::API.to_owned(), Self::UPLOADS.to_owned()]
    }

    fn authorization(&self) -> &str {
        "Bearer {token}"
    }

    fn connect(
        &self,
        repository: &str,
        client: Arc<dyn AuthorizedClient>,
    ) -> Result<Box<dyn RemoteRepository>> {
        if repository.split('/').count() != 2 {
            bail!("`{repository}` is not `owner/name`");
        }

        Ok(Box::new(GitHubRepository {
            client,
            repository: repository.to_owned(),
        }))
    }
}

impl RemoteRepository for GitHubRepository {
    fn has_tag(&self, tag: &str) -> Result<bool> {
        let response = self
            .send(HttpRequest::new(
                "GET",
                &self.api_url(&format!("git/ref/tags/{}", Self::encode(tag, true))),
            ))
            .with_context(|| format!("reading the tag {tag}"))?;

        match response.status {
            404 => Ok(false),
            _ => Self::check(&response)
                .map(|()| true)
                .with_context(|| format!("reading the tag {tag}")),
        }
    }

    fn has_release(&self, tag: &str) -> Result<bool> {
        Ok(self
            .find_release(tag)
            .with_context(|| format!("reading the release of {tag}"))?
            .is_some())
    }

    /// GitHub draft releases do not create their tag.
    fn create_tag(&self, release: &Release<'_>) -> Result<()> {
        let tag: TagObject = self
            .post(
                "git/tags",
                &json!({
                    "tag": release.tag,
                    "message": release.title,
                    "object": release.commit,
                    "type": "commit",
                }),
            )
            .and_then(|response| Ok(serde_json::from_slice(&response.body)?))
            .with_context(|| format!("creating the tag {}", release.tag))?;

        self.post(
            "git/refs",
            &json!({ "ref": format!("refs/tags/{}", release.tag), "sha": tag.sha }),
        )
        .with_context(|| format!("creating the tag {}", release.tag))?;

        Ok(())
    }

    fn create_release(&self, release: &Release<'_>) -> Result<()> {
        self.post(
            "releases",
            &json!({
                "tag_name": release.tag,
                "name": release.title,
                "body": release.notes,
                "draft": release.draft,
                "make_latest": if release.latest { "true" } else { "false" },
            }),
        )
        .with_context(|| format!("creating the release of {}", release.tag))?;

        Ok(())
    }

    fn release_assets(&self, tag: &str) -> Result<Vec<String>> {
        let release = self
            .find_release(tag)
            .with_context(|| format!("reading the release of {tag}"))?
            .with_context(|| format!("no release of {tag}"))?;

        Ok(release.assets.into_iter().map(|asset| asset.name).collect())
    }

    fn upload_asset(&self, tag: &str, name: &str, path: &Path) -> Result<()> {
        let release = self
            .find_release(tag)
            .with_context(|| format!("reading the release of {tag}"))?
            .with_context(|| format!("no release of {tag}"))?;
        // `upload_url` is a URI template: `…/assets{?name,label}`.
        let upload_url = release
            .upload_url
            .split('{')
            .next()
            .unwrap_or_default()
            .to_owned();
        let response = self.send(
            HttpRequest::new(
                "POST",
                &format!("{upload_url}?name={}", Self::encode(name, false)),
            )
            .header("Content-Type", "application/octet-stream")
            .body(HttpBody::File(path.to_owned())),
        )?;

        Self::check(&response).with_context(|| format!("uploading {name} to the release of {tag}"))
    }
}

impl GitHubRepository {
    const RELEASE_PAGE: usize = 100;

    fn api_url(&self, path: &str) -> String {
        format!("{}/repos/{}/{path}", GitHub::API, self.repository)
    }

    fn send(&self, request: HttpRequest) -> Result<HttpResponse> {
        self.client.send(
            request
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .header("User-Agent", "reman"),
        )
    }

    fn post(&self, path: &str, body: &serde_json::Value) -> Result<HttpResponse> {
        let response = self.send(
            HttpRequest::new("POST", &self.api_url(path))
                .header("Content-Type", "application/json")
                .body(HttpBody::Bytes(serde_json::to_vec(body)?)),
        )?;

        Self::check(&response)?;

        Ok(response)
    }

    fn check(response: &HttpResponse) -> Result<()> {
        if !response.is_success() {
            bail!("GitHub responded {}: {}", response.status, response.text());
        }

        Ok(())
    }

    /// GitHub finds a draft release by its tag only in the release list, whose first page has the newest releases.
    fn find_release(&self, tag: &str) -> Result<Option<ReleaseObject>> {
        let response = self.send(HttpRequest::new(
            "GET",
            &self.api_url(&format!("releases/tags/{}", Self::encode(tag, true))),
        ))?;

        if response.status != 404 {
            Self::check(&response)?;

            return Ok(Some(serde_json::from_slice(&response.body)?));
        }

        let response = self.send(HttpRequest::new(
            "GET",
            &self.api_url(&format!("releases?per_page={}", Self::RELEASE_PAGE)),
        ))?;

        Self::check(&response)?;

        let releases: Vec<ReleaseObject> = serde_json::from_slice(&response.body)?;

        Ok(releases.into_iter().find(|release| release.tag_name == tag))
    }

    /// Percent-encodes everything but unreserved characters, and `/` in a path, which tags may contain.
    fn encode(text: &str, is_path: bool) -> String {
        text.bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (byte as char).to_string()
                }
                b'/' if is_path => "/".to_owned(),
                byte => format!("%{byte:02X}"),
            })
            .collect()
    }
}
