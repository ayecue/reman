# Workers and the reman-worker protocol

An ecosystem or package manager that a reman binary doesn't link in runs in a **worker**: a native program serving
the `reman-worker` protocol on its standard input and output. The built-in Rust, TypeScript and .NET ecosystems stay
compiled into `reman-cli`; workers are for everything else, such as typeport's duplex and schema ecosystems.

## Configuration

The root `reman.toml` names each worker program in `[plugins.<name>]`:

```toml
[plugins.typeport]
path = "target/debug/reman-typeport-worker"   # relative to the repository root
build = "cargo build --quiet -p reman-typeport-worker"
ecosystems = ["schema", "duplex"]
package-managers = []
```

| Key | Meaning |
|---|---|
| `path` | The program, relative to the root |
| `build` | A command run once per run, at the root, before the program starts; optional |
| `source` | Instead of `path` and `build`: the URL of a release's `reman-plugin.json`, whose binary `reman plugins install` downloads (see [distribution.md](distribution.md)) |
| `ecosystems`, `package-managers` | What the plugin serves; at least one name |

reman does not start a plugin when all its ecosystems and package managers are linked into the running binary: a binary
composing `reman-cli` with its own ecosystems runs them in process instead.

## Worker lifecycle

1. When reman loads a repository whose `reman.toml` names a plugin, it runs `build`, starts the program and sends
   `Describe` with the repository root. The worker responds with each ecosystem's name, prefix, version source
   (manifest or history), whether it finds its own packages, and its default tasks, and each package manager's
   ecosystem, build folders, lock file support and default tasks. An unsupported name in `ecosystems` or
   `package-managers` causes repository loading to fail.
2. Each later call covers a workspace, a lock file or a release: `ReadPackages` of a workspace, `ReadVersionStates`
   of a workspace's packages, `WriteVersions` and `WriteLockVersions` of a workspace's released packages,
   `ListLockFiles`, `ReadLockChanges`, `ReadRegistryPackages`, `CreateUpdateCommand`, `CreateLockCommand`, `Detect`,
   `FindWorkspaces` and `CreateVersionFile` for `reman init`, and `CheckOptions` of `[languages.<name>]`.
3. Workers read files; reman writes them. `WriteVersions` responds with the files to write, and a later write in the
   same run reads the files an earlier one wrote.
4. reman stops every worker when the run ends.

The command fails with the worker's name and error output if the worker exits during a call, fails `Describe`, or uses
a different protocol major. A call failure (`WorkerFailure`) fails the command with the worker's message.

## The protocol

The protocol is a [typeport](https://github.com/ayecue/typeport) duplex protocol, defined in
[`protocols/reman-worker/model.protocol`](../protocols/reman-worker/model.protocol) with its history in
`protocols/reman-worker/.history`. reman is the client, the worker the provider; messages travel as binary frames over
the standard input and output of the worker (`duplex-driver-stream`).

`reman-worker-protocol` contains the Rust bindings of both roles, which `typeport generate` writes from the history
(`typeport.toml` at the root), so the crate packages without the protocol folder, and the conversions between the
protocol's types and reman's.

After changing the model:

```sh
typeport commit protocols/reman-worker   # records the change in the history, a new minor or major
typeport generate                        # rewrites the bindings
```

`cargo reman lint` checks both (the `histories` and `bindings` tasks of the root `reman.toml`). Protocol minors are
compatible within a major: a worker and reman with different minors use the lower minor. A new major needs a migration
or a worker built for it.

## Writing a worker

See [writing an ecosystem plugin](plugins.md).
