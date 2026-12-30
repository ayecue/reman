#!/usr/bin/env bash
# Protocol changes require workers built from the same commit, so this repository ignores reman.lock.
set -euo pipefail

cd "$(dirname "$0")/.."

workers=(reman-rust reman-typescript reman-dotnet reman-git reman-github)
worker_folder=target/workers
# A build of this commit gets a version of its own, so it never replaces a released worker in the shared store.
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' apps/reman-cli/Cargo.toml | head -n 1)+dev.$(git rev-parse --short HEAD)"
binary_suffix=""

case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) binary_suffix=".exe" ;;
esac

# One build per worker: a build of several packages unifies their features, and each worker compiles only its kinds.
binaries=()

for worker in "${workers[@]}"; do
    cargo build --release --quiet -p "$worker"
    binaries+=("target/release/$worker$binary_suffix")
done
cargo build --quiet -p reman-cli
rm -rf "$worker_folder"
target/debug/reman workers catalog --version "$version" --output "$worker_folder" "${binaries[@]}"
target/debug/reman workers update --catalog "reman=$worker_folder/reman-catalog.json"
target/debug/reman workers install
