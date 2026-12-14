# Distributing workers

A repository that publishes workers attaches a catalog to each release, `reman-catalog.json`, which lists every worker
of that repository at the version the release ships, with a binary per target. The newest release's catalog is always
complete, so a repository names a catalog by a URL that follows the newest release.

## The catalog

```json
{
  "format": 1,
  "workers": [
    {
      "name": "reman-typescript",
      "version": "1.0.0",
      "protocols": { "reman-ecosystem": "1.0", "reman-package-manager": "1.1", "reman-registry": "1.0" },
      "serves": { "ecosystem": ["typescript"], "package-manager": ["npm", "pnpm"], "registry": ["npm"] },
      "targets": {
        "aarch64-apple-darwin": {
          "url": "https://github.com/ayecue/reman/releases/download/v1.0.0/reman-typescript-aarch64-apple-darwin",
          "sha256": "65d6…"
        }
      }
    }
  ]
}
```

| Key | Meaning |
|---|---|
| `format` | `1`. reman refuses formats it doesn't know. |
| `name`, `version` | The worker and its semver version. |
| `protocols` | The `major.minor` of each protocol it supports. |
| `serves` | Per kind (`ecosystem`, `package-manager`, `registry`, `version-control`, `host`), the names it serves. |
| `targets` | Per target triple (as `rustc --print host-tuple` names it), the `url` of the binary and its `sha256` (64 lowercase hexadecimal digits). The URL's last segment is the binary's file name in the store. |

URLs are HTTPS; plain HTTP is accepted for `localhost`, `127.0.0.1` and `[::1]` only, and `file://` for a catalog or
binary on this machine.

`reman workers catalog` writes a catalog: it copies binaries into a folder as `<name>-<target>[.exe]` and lists them,
running each once to learn what it serves, so it runs on the target's own machine. `--merge <folder>` adds the
catalog and binaries of another folder, as a release workflow does with the catalog of each target's job:

```sh
reman workers catalog --version 1.0.0 --target x86_64-unknown-linux-gnu \
  --url https://github.com/owner/name/releases/download/v1.0.0/ --output assets target/release/my-worker
reman workers catalog --version 1.0.0 --output release-assets --merge assets-linux --merge assets-macos
```

reman's own [`release.yml`](../.github/workflows/release.yml) does this for its five workers and eight targets.

## Using workers

The root `reman.toml` names the catalogs:

```toml
[catalogs]
reman = "https://github.com/ayecue/reman/releases/latest/download/reman-catalog.json"
typeport = "https://github.com/ayecue/typeport/releases/latest/download/reman-catalog.json"
```

Without `[catalogs]`, reman takes its own catalog.

| Command | What it does |
|---|---|
| `reman workers update [NAME...] [--catalog NAME=URL]` | Reads the catalogs and locks, per worker, the newest version whose protocol majors this reman supports, reporting the versions it skips and why. Two catalogs offering a worker of one name, or two workers serving one kind under one name, are an error. `--catalog` reads a catalog of `[catalogs]` from another URL or a file path without changing the URL recorded in `reman.lock`. |
| `reman workers install` | Downloads each locked worker's binary for this platform the store lacks, or whose installed binary differs from the SHA-256 in `reman.lock` (another build of that version), checks the download's SHA-256 against `reman.lock`, refusing a mismatch without installing anything, and starts it once to write its `description.json`. Installing a development build (a version such as `1.1.0+dev.0e5721e`) removes the worker's other development builds from the store; released versions stay. |
| `reman workers list` | Each locked worker's version, kinds, and whether it is installed. |
| `reman workers catalog` | Writes or extends a catalog, as above. |

Only `update` and `install` read catalogs and download. Every other command reads `reman.lock` and the store, and
never downloads: a kind and name no locked worker serves fails naming `[catalogs]`, `reman workers update` and
`reman workers install`; a missing binary, or one whose SHA-256 differs from `reman.lock` (checked every time a worker
starts), fails naming `reman workers install`; `[catalogs]` that differ from the lock's fail naming
`reman workers update`. That makes runs reproducible and CI deterministic.

Downloads go through rustls with the Mozilla root certificates and use the proxy of `HTTPS_PROXY`, `HTTP_PROXY` or
`ALL_PROXY`.

## `reman.lock`

`reman workers update` writes `reman.lock` at the repository root; commit it. Format 2:

```toml
# Written by `reman workers update`; `reman workers install` downloads the workers it pins.

format = 2

[catalogs]
reman = "https://github.com/ayecue/reman/releases/latest/download/reman-catalog.json"

[workers.reman-git]
catalog = "reman"
version = "1.0.0"

[workers.reman-git.protocols]
reman-vcs = "1.0"

[workers.reman-git.serves]
version-control = ["git"]

[workers.reman-git.targets.aarch64-apple-darwin]
url = "https://github.com/ayecue/reman/releases/download/v1.0.0/reman-git-aarch64-apple-darwin"
sha256 = "65d6…"
```

reman's own repository is the exception: it always runs the workers built from its commit, so its lock lists local
`file://` binaries and Git ignores it (see [releasing.md](releasing.md#workers-of-the-same-commit)).

## The store

Binaries live in `<cache>/workers/<name>/<version>/<file>`, next to the `description.json` their install wrote, where
`<cache>` is:

| Platform | Folder |
|---|---|
| macOS | `~/Library/Caches/reman` |
| Linux and others | `$XDG_CACHE_HOME/reman` when it is absolute, else `~/.cache/reman` |
| Windows | `%LOCALAPPDATA%\reman` |

The store is shared by the repositories of a user; deleting it costs only a new `reman workers install`.

## CI

Commit `reman.lock`, and run `reman workers install` as a step before the reman commands; caching `<cache>/workers`
between runs saves the download.

## Signing

There is no signing yet: the SHA-256 that `reman workers update` copies from the catalog into `reman.lock` is the
integrity check, so a committed lock protects every later install and run from a changed or tampered binary, but
trusts the catalog at the time of the update. Signing would let reman also check that the publisher built the catalog
and binaries: a signature of `reman-catalog.json` (for example minisign or Sigstore with the release workflow's OIDC
identity) attached to the release, a public key or identity named in `reman.toml` next to the catalog, and
verification during `update` before the hashes enter `reman.lock`.
