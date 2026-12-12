# Releasing reman

reman releases itself. Its 19 published crates inherit `[workspace.package] version`, so they form one version group
and always share a version. `[languages.rust] publish = true` in the root [`reman.toml`](../reman.toml) makes
`release publish` upload them to crates.io; `reman-cli`, the one app, gets the tag `v<version>` and a GitHub release.

Releases publish from GitHub Actions: the workflow [`release.yml`](../.github/workflows/release.yml), started by hand
on `main`, runs `cargo reman release publish` with a short-lived crates.io token from trusted publishing and the job's
`GITHUB_TOKEN`, so no release token is stored anywhere.

```sh
cargo reman change rs/reman-core:minor -m "…"      # change files while working
cargo reman release prepare --dry-run             # the version, changelogs and Cargo.toml/Cargo.lock edits
cargo reman release prepare                       # the release commit
git add -A && git commit -m "release 0.2.0"      # then git push: main on GitHub
gh workflow run release.yml -R ayecue/reman --ref main                   # dry run (the default)
gh workflow run release.yml -R ayecue/reman --ref main -f dry-run=false  # publish
```

1. **Prepare** the release on `main`: `cargo reman release prepare` bumps the version group, writes the changelogs and
   `.changes/release.toml`, and updates `Cargo.toml` and `Cargo.lock`. The workflow sets no version: it publishes the
   versions of the commit it runs on, and refuses one whose versions differ from `.changes/release.toml`.
2. **Commit and push** to `main`. The workflow checks out the tip of `main` when it starts and tags that commit, so
   push nothing else to `main` until the run starts.
3. **Dispatch** "Release" on `main` (Actions, Release, Run workflow, or `gh workflow run`). The input `dry-run`,
   checked by default, runs `cargo reman release publish --dry-run`: it lists the crates crates.io lacks with their
   `cargo publish` command, then the tag `v<version>` and the release "reman-cli <version>". A real publish unchecks
   it (`-f dry-run=false`).
4. **Approve** the run: the job runs in the environment `release`, which waits for the review of `ayecue`, dry runs
   included, since the token exchange needs the environment. It then builds reman, exchanges the job's OIDC token for
   a crates.io token (`rust-lang/crates-io-auth-action`), uploads the crates crates.io lacks, and creates the tag and
   the GitHub release with the job's `GITHUB_TOKEN` (`contents: write`).

A publish that stops part of the way can run again on the same commit: it skips the crates crates.io has and a tag
that names HEAD. After a rate limit of crates.io, `release publish` waits for the time crates.io names and publishes
the crates it lacks. The crates.io token expires 30 minutes after the exchange, so a release of several new crates,
which crates.io limits to 1 per 10 minutes past a burst of 5, stops with an authentication error past that; running
the workflow again publishes the crates that remain absent.

`cargo reman release publish --env-file .env` still publishes from a local checkout with tokens in `.env`
([`.env.example`](../.env.example)), as the first publish below did.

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
`v<version>` at HEAD with the release in one step. A tag pushed by hand before the run would make `release publish`
report "tagged at HEAD already" and create no GitHub release.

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
