#!/usr/bin/env bash
# Idempotent Cloud Agent install: sibling checkouts for path dependencies, then cargo fetch.
# Cargo.toml expects ../sdo and ../mtree next to this repo. No release build, no datasets.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
parent="$(cd "$root/.." && pwd)"

clone_if_missing() {
  local name="$1"
  local url="$2"
  local dest="$parent/$name"
  if [[ -d "$dest/.git" ]]; then
    return 0
  fi
  if [[ -e "$dest" ]]; then
    echo "cloud-install: $dest exists but is not a git checkout" >&2
    exit 1
  fi
  git clone "$url" "$dest"
}

clone_if_missing sdo "https://github.com/5imonk/sdo.git"
clone_if_missing mtree "https://github.com/5imonk/mtree.git"

(cd "$root" && cargo fetch)
(cd "$parent/sdo" && cargo fetch)
