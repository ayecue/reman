#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

failures=0

read_crates() {
  cargo tree --locked -e normal -p "$1" -f '{p} [{f}]' --prefix none | sort -u
}

refuse() {
  local package=$1 crates=$2
  shift 2

  for crate in "$@"; do
    if grep -q "^$crate v" <<<"$crates"; then
      echo "error: $package links $crate"
      failures=$((failures + 1))
    fi
  done
}

expect_features() {
  local package=$1 crates=$2 crate=$3 features=$4 actual_features

  actual_features=$(sed -n "s/^$crate v.* \[\(.*\)\]$/\1/p" <<<"$crates")

  if [ "$actual_features" != "$features" ]; then
    echo "error: $package compiles $crate with the features [$actual_features], not [$features]"
    failures=$((failures + 1))
  fi
}

for worker_features in \
  "reman-git vcs" \
  "reman-github host" \
  "reman-rust ecosystem,package-manager,registry" \
  "reman-typescript ecosystem,package-manager,registry" \
  "reman-dotnet ecosystem,package-manager,registry"; do
  read -r worker features <<<"$worker_features"
  crates=$(read_crates "$worker")

  refuse "$worker" "$crates" reman-protocol-client reman-core reman-worker-manager reman-cli duplex-client
  expect_features "$worker" "$crates" reman-protocol-provider "$features"
  expect_features "$worker" "$crates" reman-worker "$features"
  expect_features "$worker" "$crates" duplex-provider-driver-worker child
  expect_features "$worker" "$crates" duplex-transport-worker child
done

cargo build --locked --quiet -p reman-cli
catalogs=$(mktemp -d)
trap 'rm -rf "$catalogs"' EXIT

for worker_protocols in \
  "reman-git reman-vcs" \
  "reman-github reman-host" \
  "reman-rust reman-ecosystem,reman-package-manager,reman-registry" \
  "reman-typescript reman-ecosystem,reman-package-manager,reman-registry" \
  "reman-dotnet reman-ecosystem,reman-package-manager,reman-registry"; do
  read -r worker protocols <<<"$worker_protocols"
  cargo build --locked --quiet -p "$worker"
  target/debug/reman workers catalog --version 0.0.0 --output "$catalogs/$worker" "target/debug/$worker" >/dev/null
  actual_protocols=$(jq -r '.workers[0].protocols | keys | join(",")' "$catalogs/$worker/reman-catalog.json")

  if [ "$actual_protocols" != "$protocols" ]; then
    echo "error: $worker describes the protocols [$actual_protocols], not [$protocols]"
    failures=$((failures + 1))
  fi
done

for package in reman-cli reman-core reman-worker-manager; do
  crates=$(read_crates "$package")

  refuse "$package" "$crates" reman-protocol-provider reman-worker duplex-provider
  expect_features "$package" "$crates" duplex-client-driver-worker host
  expect_features "$package" "$crates" duplex-transport-worker host
done

refuse reman-protocol-client "$(read_crates reman-protocol-client)" reman-protocol-provider
refuse reman-protocol-provider "$(read_crates reman-protocol-provider)" reman-protocol-client

if [ "$failures" -gt 0 ]; then
  exit 1
fi

echo "ok: the workers link only the provider side with their own kinds, and reman only the client side"
