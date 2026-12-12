# Releasing reman

reman releases itself. Its 19 published crates inherit `[workspace.package] version`, so they form one version group
and always share a version. `[languages.rust] publish = true` in the root [`reman.toml`](../reman.toml) makes
`release publish` upload them to crates.io; `reman-cli`, the one app, gets the tag `v<version>` and a GitHub release.

reman uses pull-request versioning (`versioning = "pull-request"` in `[repository]`): each pull request raises the
versions of its own changes, and merging it into `main` publishes them from GitHub Actions. The workflow
[`release.yml`](../.github/workflows/release.yml) runs `cargo reman release publish` with a short-lived crates.io token
from trusted publishing and the job's `GITHUB_TOKEN`, so no release token is stored anywhere.

```sh
cargo reman change rs/reman-core:minor -m "…"      # change files while working, committed with the work
cargo reman release prepare --dry-run             # the version, changelogs and Cargo.toml/Cargo.lock edits
cargo reman release prepare                       # the version raise, in a commit of its own
git add -A && git commit -m "Release 0.2.0"
cargo reman check --base origin/main              # what the pull request's "Release check" runs
```

1. **Raise the versions in the pull request.** `cargo reman release prepare` raises the version group by the highest
   level of the change files, writes the changelogs and `.changes/release.toml`, updates `Cargo.toml` and
   `Cargo.lock`, and moves the change files into `.changes/<date>/`. A pull request that needs no release, with only
   `none` change files or no changed crate, skips this step.
2. **Release check.** CI's job "Release check" checks out the head of the pull request and runs
   `cargo reman check --base origin/main`. It fails when the branch doesn't contain the head of `main`, when a version
   differs from the one the release record of `main` and the branch's change files produce, or when a changed crate has
   no change file ([Pull-request versioning](configuration.md#pull-request-versioning)). After another pull request
   raised the versions, the raise is stale: rebase onto `main`, drop the "Release" commit, run
   `cargo reman release prepare` again and force-push.
3. **Merge.** The push to `main` that changes `.changes/release.toml` starts "Release", which runs in the environment
   `release` and waits for the review of `ayecue`. It then builds reman, exchanges the job's OIDC token for a
   crates.io token (`rust-lang/crates-io-auth-action`), uploads the crates crates.io lacks, and creates the tag
   `v<version>` and the release "reman-cli <version>" with the job's `GITHUB_TOKEN` (`contents: write`). A push that
   changes no version doesn't start it. A change that reaches `main` without `reman release prepare`, such as a push
   that bypasses branch protection, doesn't pass silently: "Release check" runs `cargo reman check` on every push to
   `main`, and "Release" before publishing; both fail until a pull request names the change and prepares its release
   ([Pull-request versioning](configuration.md#pull-request-versioning)). Approve a run before merging the next raise: of several runs waiting in the
   concurrency group `release`, GitHub cancels all but the newest, and the versions of a cancelled commit are never
   uploaded.
4. **By hand.** "Release" can also be dispatched on `main` (Actions, Release, Run workflow, or
   `gh workflow run release.yml -R ayecue/reman --ref main`). The input `dry-run`, checked by default, runs
   `cargo reman release publish --dry-run`: it lists the crates crates.io lacks with their `cargo publish` command,
   then the tag and the release. `-f dry-run=false` publishes.

The workflow publishes the versions of the commit it runs on and refuses one whose versions differ from
`.changes/release.toml`. A publish that stops part of the way runs again on the same commit (Re-run jobs): it skips
the crates crates.io has, and creates the GitHub release of a tag that names HEAD without one. After a rate limit of
crates.io, `release publish` waits for the time crates.io names and publishes the crates it lacks. The crates.io token
expires 30 minutes after the exchange, so a release of several new crates, which crates.io limits to 1 per 10 minutes
past a burst of 5, stops with an authentication error past that; running the workflow again publishes the crates that
remain absent.

`cargo reman release publish --env-file .env` still publishes from a local checkout with tokens in `.env`
([`.env.example`](../.env.example)), as the first publish below did.

## Branch protection

The release check compares the pull request with `main` as it was when the check ran, and GitHub doesn't run it again
when `main` moves. A branch protection rule (or ruleset) for `main` makes the check apply at merge time:

- **Require a pull request before merging**, so every change to `main` passes the check;
- **Require status checks to pass before merging** with the required check **Release check** (and the "Rust" jobs);
- **Require branches to be up to date before merging**: GitHub merges a branch only when it contains the head of
  `main`, so after another pull request merged, the branch is updated and the check runs again, which reports a stale
  raise.

Merge commits, squash merges and rebase merges all work: each puts the raise of the pull request on `main` as checked.

## Trusted publishing (one-time setup)

1. **crates.io** (done): for each of the 19 crates, Settings, Trusted Publishing: the repository `ayecue/reman`, the
   workflow `release.yml` and the environment `release`. A crate published for the first time has no settings yet:
   it is published locally once, then configured.
2. **GitHub environment `release`**: the required reviewer `ayecue` (done) and a deployment rule for the branch
   `main` (to do: the rule allows only the tags `v*` so far, and GitHub refuses a run on `main` with it). The tag rule
   `v*` matches no run of this workflow and can be deleted: `release publish` creates the tag, the workflow never
   starts from one.
3. **Revoke** the crates.io API token and the personal access token of the first publish, and empty `.env`.

reman starts a release from a branch rather than a tag because `release publish` decides the tag: it creates the tag
`v<version>` at HEAD, then the release. A tag pushed by hand at HEAD before the run gets its release; one that names a
commit outside the history of HEAD stops the run.

## First publish (local)

Done: reman 0.1.0, its 19 crates, the tag `v0.1.0` and the release "reman-cli 0.1.0". This section records
how it was published.

The first release is the current `0.1.0` that `.changes/release.toml` records; nothing is bumped. It is published from
the owner's machine with his tokens, since crates.io trusts a workflow only for crates that exist. The order across
the repositories:

1. **typeport** first, following typeport's `docs/releasing.md` ("First publish (local)"): reman's crates depend on
   typeport's `duplex-core`, `duplex-driver-stream`, `typecast-binary`, `typecast-core` and `typedef-core` from
   crates.io.
2. **reman**, below.
3. **typeport's `reman-plugins`** then builds on the published reman (typeport's `docs/releasing.md`).

reman's steps:

1. **Depend on the published typeport.** Done: the root `Cargo.toml` has no `[patch.crates-io]`, and `Cargo.lock`
   takes `duplex-core`, `duplex-driver-stream`, `typecast-binary`, `typecast-core` and `typedef-core` from crates.io.
   The `histories` and `bindings` lint tasks run the `typeport` command
   (`cargo install typeport-cli --version 0.1.0 --locked`). Check at the commit to publish (`cargo reman check`,
   `cargo reman lint`, `cargo reman test`, `cargo package --workspace --exclude reman-worker-test`).
2. **Tokens.** `.env` (ignored by git) lists the variables of [`.env.example`](../.env.example); fill in:
   - `CARGO_REGISTRY_TOKEN`: a crates.io API token with the scopes `publish-new` and `publish-update`;
   - `GITHUB_TOKEN`: a fine-grained personal access token for `ayecue/reman` with Contents: read and write.

   reman refuses an env file that git tracks, and names every token it lacks before uploading anything. It passes the
   tokens to `cargo publish` and the GitHub client through their environment, never on a command line, and prints none.
3. **Push** the commit: the tag is created at HEAD through GitHub's API, so HEAD must be on GitHub.
4. **Dry run:** `cargo reman release publish --dry-run --env-file .env`. It looks the 19 crates up on crates.io and
   lists the `CARGO_TARGET_DIR=target/publish cargo publish --locked --package …` command of those it lacks, then the
   tag `v0.1.0` and the release "reman-cli 0.1.0" (latest).
5. **Publish:** `cargo reman release publish --env-file .env`. crates.io
   [limits new crates](https://crates.io/docs/rate-limits) to a burst of 5, then 1 per 10 minutes: past the burst,
   `cargo publish` stops with `429 Too Many Requests … Please try again after <date> GMT`, and reman waits until that
   time (plus 5 seconds), looks the crates up again and runs `cargo publish` for those crates.io lacks. Any other
   failure stops it. The 19 new crates take about (19 − 5) × 10 = 140 minutes, plus the builds. Before uploading,
   reman removes the folders `cargo package` or an earlier publish unpacked for these crates at these versions under
   `$CARGO_HOME/registry/src/-<hash>/` and empties `target/publish`, the `CARGO_TARGET_DIR` of `cargo publish`:
   Cargo never refreshes those folders or builds for an unchanged version, so it would verify the crates against
   stale sources.
