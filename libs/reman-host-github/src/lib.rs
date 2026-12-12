use anyhow::{Context, Result};
use octocrab::Octocrab;
use octocrab::params::repos::Reference;
use octocrab::repos::releases::MakeLatest;
use reman_host_core::{Host, Release, RemoteRepository};
use serde::Deserialize;
use serde_json::json;
use tokio::runtime::Runtime;

pub struct GitHub;

pub struct GitHubRepository {
    client: Octocrab,
    runtime: Runtime,
    owner: String,
    name: String,
}

#[derive(Deserialize)]
struct TagObject {
    sha: String,
}

impl GitHub {
    const HOST: &str = "github.com";
    const TOKEN_VARIABLES: [&str; 2] = ["GITHUB_TOKEN", "GH_TOKEN"];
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

    fn connect(&self, repository: &str, token: Option<&str>) -> Result<Box<dyn RemoteRepository>> {
        let (owner, name) = repository
            .split_once('/')
            .with_context(|| format!("`{repository}` is not `owner/name`"))?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let client = {
            let _context = runtime.enter();
            let builder = Octocrab::builder();

            match token {
                Some(token) => builder.personal_token(token.to_owned()).build()?,
                None => builder.build()?,
            }
        };

        Ok(Box::new(GitHubRepository {
            client,
            runtime,
            owner: owner.to_owned(),
            name: name.to_owned(),
        }))
    }
}

impl RemoteRepository for GitHubRepository {
    fn has_tag(&self, tag: &str) -> Result<bool> {
        let reference = Reference::Tag(tag.to_owned());
        let response = self.runtime.block_on(
            self.client
                .repos(&self.owner, &self.name)
                .get_ref(&reference),
        );

        match response {
            Ok(_) => Ok(true),
            Err(octocrab::Error::GitHub { source, .. }) if source.status_code == 404 => Ok(false),
            Err(error) => Err(error).with_context(|| format!("reading the tag {tag}")),
        }
    }

    /// Create the annotated tag first because GitHub draft releases do not create their tag.
    fn create_release(&self, release: &Release<'_>) -> Result<()> {
        let repository = self.client.repos(&self.owner, &self.name);
        let tag_route = format!("/repos/{}/{}/git/tags", self.owner, self.name);
        let tag_body = json!({
            "tag": release.tag,
            "message": release.title,
            "object": release.commit,
            "type": "commit",
        });
        let latest = if release.latest {
            MakeLatest::True
        } else {
            MakeLatest::False
        };

        self.runtime.block_on(async {
            let tag: TagObject = self.client.post(tag_route, Some(&tag_body)).await?;

            repository
                .create_ref(&Reference::Tag(release.tag.to_owned()), tag.sha)
                .await?;
            repository
                .releases()
                .create(release.tag)
                .name(release.title)
                .body(release.notes)
                .draft(release.draft)
                .make_latest(latest)
                .send()
                .await?;

            Ok::<_, octocrab::Error>(())
        })?;

        Ok(())
    }
}
