# Distributing a worker

A worker is a native program (see [workers.md](workers.md) and [plugins.md](plugins.md)). A repository can build it
from source with `path` and `build`, or download a released binary with `source`, which this page describes.

## Releasing a plugin

A plugin's repository attaches to each GitHub release (or any HTTPS location):

- the worker binary for each target triple it supports, with the target in the file name, such as
  `reman-typeport-worker-aarch64-apple-darwin` or `reman-typeport-worker-x86_64-pc-windows-msvc.exe`;
- `reman-plugin.json`, the manifest listing them.

```json
{
  "format": 1,
  "name": "typeport",
  "version": "0.1.0",
  "ecosystems": ["schema", "duplex"],
  "package-managers": [],
  "binaries": {
    "aarch64-apple-darwin": {
      "url": "https://github.com/ayecue/typeport/releases/download/v0.1.0/reman-typeport-worker-aarch64-apple-darwin",
      "sha256": "9f2c…"
    },
    "x86_64-unknown-linux-gnu": {
      "url": "https://github.com/ayecue/typeport/releases/download/v0.1.0/reman-typeport-worker-x86_64-unknown-linux-gnu",
      "sha256": "41d0…"
    }
  }
}
```

| Key | Meaning |
|---|---|
| `format` | `1`. reman refuses formats it doesn't know. |
| `name`, `version` | The plugin and its semver version. |
| `ecosystems`, `package-managers` | What the worker serves. `reman plugins update` refuses a manifest that doesn't serve what `reman.toml` names. |
| `binaries` | Per target triple (as `rustc --print host-tuple` names it), the absolute `url` of the binary and its `sha256` (64 lowercase hexadecimal digits). The URL's last segment is the binary's file name in the cache. |

URLs are HTTPS; plain HTTP is accepted for `localhost`, `127.0.0.1` and `[::1]` only, for local mirrors and tests.
typeport's `reman-plugins` branch builds `reman-typeport-worker` for eight targets and writes the manifest with
`tools/reman-plugins/scripts/reman-plugin.mjs` in its release workflow.

## Using a released plugin

The root `reman.toml` names the manifest:

```toml
[plugins.typeport]
source = "https://github.com/ayecue/typeport/releases/download/v0.1.0/reman-plugin.json"
ecosystems = ["schema", "duplex"]
```

`source` replaces `path` and `build`; a plugin has one or the other. A URL of one release pins that release; GitHub's
`https://github.com/<owner>/<name>/releases/latest/download/reman-plugin.json` follows the newest release whenever
`reman plugins update` runs. The URL rather than a `github = "owner/name"` shorthand makes reman independent of a
host and its API (no token, no rate limit, no tag template: typeport tags `v0.1.0`, reman `reman-cli/v0.1.0`), and
serves mirrors and local servers alike.

## `reman.lock`

`reman plugins update` writes `reman.lock` at the repository root; commit it. It pins each `source` plugin's release
and binaries:

```toml
# Written by `reman plugins update`; `reman plugins install` downloads the binaries it pins.

version = 1

[plugins.typeport]
source = "https://github.com/ayecue/typeport/releases/download/v0.1.0/reman-plugin.json"
version = "0.1.0"

[plugins.typeport.binaries.aarch64-apple-darwin]
url = "https://github.com/ayecue/typeport/releases/download/v0.1.0/reman-typeport-worker-aarch64-apple-darwin"
sha256 = "9f2c…"
```

## Commands

| Command | What it does |
|---|---|
| `reman plugins install` | Downloads the binary `reman.lock` pins for this platform of each `source` plugin the cache lacks, checks its SHA-256 against `reman.lock`, refusing a mismatch without writing anything, and makes it executable. Uses no manifest. |
| `reman plugins update [NAME...] [--dry-run]` | Reads the manifest of each `source` (default: every plugin, removing the entries of plugins `reman.toml` no longer names) and writes their releases into `reman.lock`. |
| `reman plugins list` | Each plugin's version, source, and its binary for this platform: cached, absent, differing from `reman.lock`, not locked, or not released for this platform. |

Only `install` and `update` use the network. Every other command (`check`, `lint`, `release …`) finds the binary in
the cache and never downloads: a plugin `reman.lock` doesn't pin, or pins for another `source`, fails with
`run reman plugins update <name>`; a binary absent from the cache, or differing from `reman.lock`, fails with
`run reman plugins install`; a release without a binary for this platform names the platform and the ones it has.
That makes runs reproducible and CI deterministic.

Downloads go through rustls with the Mozilla root certificates (webpki-roots) and use the proxy of `HTTPS_PROXY`,
`HTTP_PROXY` or `ALL_PROXY`, except for hosts in `NO_PROXY`.

## The cache

Binaries live in `<cache>/plugins/<name>/<version>/<target>/<file>`, where `<name>` is the key of `[plugins.<name>]`
and `<cache>` is:

| Platform | Folder |
|---|---|
| macOS | `~/Library/Caches/reman` |
| Linux and others | `$XDG_CACHE_HOME/reman` when it is absolute, else `~/.cache/reman` |
| Windows | `%LOCALAPPDATA%\reman` |

The cache is shared by the repositories of a user; deleting it costs only a new `reman plugins install`.

## CI

Commit `reman.lock`, and run `reman plugins install` as a step before the reman commands; caching `<cache>/plugins`
between runs saves the download. A changed `reman.toml` source without `reman plugins update` fails the run instead
of resolving a release on its own.

## Signing

There is no signing yet: the SHA-256 that `reman plugins update` copies from the manifest into `reman.lock` is the
integrity check, so a committed lock protects every later install from a changed or tampered download, but trusts the
manifest at the time of the update. Signing would let reman also check that the plugin's publisher built the
manifest and binaries: a signature of `reman-plugin.json` (for example minisign or Sigstore with the release workflow's
OIDC identity) attached to the release, a public key or identity named in `reman.toml` next to `source`, and
verification during `update` before the hashes enter `reman.lock`.
