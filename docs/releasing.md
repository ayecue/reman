# Releasing reman

reman releases itself. Its 19 published crates inherit `[workspace.package] version`, so they form one version group
and always share a version. `[languages.rust] publish = true` in the root [`reman.toml`](../reman.toml) makes
`release publish` upload them to crates.io; `reman-cli`, the one app, gets the tag `v<version>` and a GitHub release.

```sh
cargo reman change rs/reman-core:minor -m "…"      # change files while working
cargo reman release prepare --dry-run             # the version, changelogs and Cargo.toml/Cargo.lock edits
cargo reman release prepare                       # then commit and push
cargo reman release publish --dry-run --env-file .env
cargo reman release publish --env-file .env       # the crates crates.io lacks, the tag and the GitHub release
```

A publish that stops part of the way can run again: it skips the crates crates.io has and a tag that names HEAD.
After a rate limit of crates.io, `release publish` waits for the time crates.io names and publishes the crates it
lacks.

## First publish (local)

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

## Trusted publishing afterwards

Once every crate exists on crates.io:

1. **crates.io:** for each `reman-*` crate, Settings, Trusted Publishing: the repository `ayecue/reman`, a workflow
   `release.yml` and the environment `release`.
2. **GitHub:** an environment `release` with required reviewers, and a workflow `release.yml`, started by hand, that
   runs in it with `id-token: write` and `contents: write`: `rust-lang/crates-io-auth-action` exchanges the OIDC
   token for a short-lived `CARGO_REGISTRY_TOKEN`, and `cargo reman release publish` uploads and releases with it and
   the job's `GITHUB_TOKEN`.
3. **Revoke** the crates.io API token and the personal access token, and empty `.env`.
