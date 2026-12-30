# Workers

reman has no built-in implementations. Five kinds of extension run in **workers**, native programs that reman starts on
demand and communicates with over their standard input and output. Every worker serves the protocol `reman-worker`,
which describes what it serves, and the protocol of each kind it serves:

| Kind | Protocol | Serves |
|---|---|---|
| ecosystem | `reman-ecosystem` | a language's packages, versions, the file writes of version changes, lock commands, default tasks |
| package manager | `reman-package-manager` | detection, workspaces, packages, lock files, update commands, upload plans |
| registry | `reman-registry` | version lookups and the classification of upload failures; its token variables and origins |
| version control | `reman-vcs` | the checkout's state, revisions, changed paths, file texts and histories, tags |
| host | `reman-host` | the hosted repository of a remote, tags, releases and their assets; its token variables and origins |

A worker serves one or more kinds, each under names it chooses, and says which on `reman-worker`. The
official workers are listed in the [README](../README.md#workers); typeport's worker serves the ecosystems `duplex` and
`schema`. reman picks a worker by kind and name: `[workspace] language` names an ecosystem, `package-manager` and
`registry` of `[languages.<language>]` a package manager and a registry, `[repository] vcs` and `host` a version
control and a host. Two locked workers serving one kind under one name are an error.

## Lifecycle

1. `reman workers install` writes each worker's `description.json` next to its binary: what its `Describe` returned
   (protocols, names, prefixes, build folders, default tasks, token variables and origins). A run reads these without
   starting anything.
2. reman starts a worker on the first call that needs it, at most once per run, in the repository root, with the
   environment of reman minus every token variable. It checks the binary's SHA-256 against `reman.lock` first. One
   connection carries a channel per protocol: reman opens `reman-worker` first and requests `Describe`, then opens only
   the protocols the worker describes, each when a call first needs it. A worker that doesn't accept `reman-worker`,
   or a protocol it describes, within 10 seconds stops the command with the worker's name and the protocol, since a
   worker silently drops the opening of a protocol it doesn't serve.
3. Every call covers a batch: the packages of every workspace of a package manager, the lock files of every workspace,
   the texts of many paths at a revision, the history of a file, the releases of every app. Workers read files; reman
   writes them. A worker returns the file writes and the commands, and reman shows, writes and runs them, so dry runs,
   logging and the environment exist only in reman.
4. Within a run, reman reuses the response of an identical read (version control reads other than the checkout's
   state, lock files and lock changes) instead of repeating the read.
5. When the run ends, reman closes the connections, waits up to 5 seconds and stops the workers that are still running.

The command fails when a worker exits during a call, uses another protocol major, or fails a call. It names the worker
and includes the worker's message and the end of its error output.

## Threads, health checks and timeouts

Every protocol checks the connection's health with duplex's defaults: a ping every 5 seconds, unhealthy after 2 missed,
closed after 3. A worker must therefore never block the thread that serves its channels. `reman-worker` serves with
[typeport](https://github.com/ayecue/typeport)'s `duplex-provider-driver-worker` (feature `child`): `Worker::serve` reserves
standard output for the protocols, exits with status 101 on a panic and ends when reman closes its input, and each
kind's calls run on a `HandlerThread` of their own, one after another in the order they arrive, so the channels'
thread is free for routing, pings and the requests a handler sends through reman (a `LocalCaller` on the channel). A
worker written without `reman-worker` must do the same: a call that blocks the channels' thread for 20 seconds closes
the connection, and the command fails with the worker's name and "it stopped responding to health checks". reman
starts workers with the same crate's feature `host` (`Command`, `ProcessThread`).

Short calls have a total timeout; calls whose work grows with their input stream their results, one item per entry of
the request (workspace, package, lock file, path, base, pair, tag, asset), and have a timeout for no progress instead,
which every item resets:

| Timeout | Calls |
|---|---|
| 30 s in total | `Describe`, `CheckOptions`, `CreateLockCommand`, `CreateVersionFiles`, `Detect`, `ListLockFiles`, `CreateUpdateCommands`, `NamePackageFiles`, `ClassifyUploadFailure`, `ResolveRevisions`, `ReadTags`, `ReadIndex`, `FindRepository` |
| 120 s in total | `WriteVersions`, `WriteLockVersions`, `CreatePublishPlan`, `ReadCheckout` |
| 60 s without an item | `FindWorkspaces` and `ReadPackages` of both kinds, `ReadVersionStates`, `ReadLockChanges`, `ReadRegistryPackages`, `ReadFiles` |
| 90 s without an item | `LookUpVersions`, `ReadReleases`, `CreateTags`, `CreateReleases` |
| 5 min without an item | `CheckAncestors`, `FindLastCommits`, `ReadChangedPaths`, `ReadFileHistory` |
| 11 min without an item | `UploadAssets`, and `SendRequest` from the worker to reman |

When a call times out, reman fails the command with the worker's name, the call and "gave no response to … within …"
or "made no progress on … within …", and stops the worker; it doesn't send the call again.

## Tokens and requests

Tokens never go to workers: reman sends a registry's or host's authenticated requests for it:

- The registry and host protocols have a message from the worker to reman, `SendRequest`: method, URL, headers, and a
  body of bytes or of a local file path, which reman streams from disk (release assets don't travel through the pipe),
  plus the registry or host whose credential applies. Its response is a stream: a `Waiting { until, reason }` item
  for each wait before reman sends the request again, then exactly one end, `Response` with the status, the headers
  and the body, or `Failed` with the reason reman sent no request or gave up. A registry's or host's own streams forward
  each wait as a `Waiting` item of theirs, so a wait doesn't count as no progress and reman logs it.
- Each registry and host declares the origins its token may go to, such as `https://api.github.com` and
  `https://uploads.github.com` for GitHub, and the `Authorization` value with `{token}`, such as `Bearer {token}`.
  reman applies the credential only to a request whose origin (scheme, host and port, exact) is declared, HTTPS unless
  it's on the local host; any other request fails with an error naming the origin. A worker's own `Authorization`
  header is refused, and a worker can only use the credential of a registry or host it serves.
- Workers start without the token variables any locked registry or host declares, and without the ones reman knows
  (`CARGO_REGISTRY_TOKEN`, `GH_TOKEN`, `GITHUB_TOKEN`, `NODE_AUTH_TOKEN`, `NPM_TOKEN`, `NUGET_API_KEY`, and
  `ACTIONS_ID_TOKEN_REQUEST_TOKEN`, which requests the CI's identity).
- The commands reman runs itself, such as `cargo publish`, `npm publish` and `dotnet nuget push`, get the registry's
  token in their environment.

reman retries `GET` and `HEAD` after `429`, `5xx`, GitHub's secondary rate limit (`403` with `Retry-After` or
`X-RateLimit-Remaining: 0`), a reset connection or a timeout. It retries other methods only after `429` or `503` with
`Retry-After`, which say the server didn't process them. It waits as `Retry-After` or
`X-RateLimit-Reset` says, else 2 seconds doubling, at most 5 attempts and 180 seconds of waiting per request, and logs
each wait. One attempt may take 60 seconds, or 600 seconds with a file body and for downloads of workers, which go
through the same rules.

## The protocols

The protocols are [typeport](https://github.com/ayecue/typeport) duplex protocols in [`protocols/`](../protocols),
each with its history; the data types they share are the schema [`schemas/reman`](../schemas/reman). reman is the
client and the worker the provider; messages travel as binary frames over the worker's standard input and output
(`duplex-client-driver-worker` and `duplex-provider-driver-worker`). `typeport generate` writes the Rust bindings (`typeport.toml` at the root): the schema into
`reman-schema`, reman's side into `reman-protocol-client`, and a worker's side into `reman-protocol-provider`, with a
feature per kind, so reman compiles no provider and a worker no client and only the protocols of its kinds.

`reman-worker` has one message, `Describe`: the protocols the worker serves, each at its `major.minor`, and per kind
what it serves through it (ecosystems, package managers, registries, version controls, hosts). Every worker serves it,
so `reman-protocol-provider` compiles it without a feature. A kind's protocol carries only its session at the opening
(the repository root, or the folder for version control). `reman workers catalog` records the described protocols and
names in the catalog, and `reman.lock` copies them.

After changing a model:

```sh
typeport commit --root schemas schemas/reman --confirmed      # records the change, a new minor or major
typeport commit --root schemas protocols/reman-registry --confirmed
typeport generate                                             # rewrites the bindings
```

`cargo reman lint` checks both (the `histories` and `bindings` tasks of the root `reman.toml`). Protocol minors are
compatible within a major: a worker and reman with different minors use the lower one. `reman workers update` locks
only worker versions whose protocol majors this reman supports.

See [writing a worker](writing-workers.md) and [distributing workers](distribution.md).
