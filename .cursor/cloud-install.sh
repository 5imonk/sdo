#!/usr/bin/env bash
# Idempotent Cloud Agent install for the eval/standalone checkout.
# The eval crate depends on ../sdo (library on main) and that library on ../mtree.
# The cloud checkout of this repo is always named sdo. If eval/standalone occupies
# that folder, ../sdo is the eval tree itself. Move eval to ../eval and leave main
# in ../sdo. No release build, no datasets.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
parent="$(cd "$root/.." && pwd)"

clone_mtree() {
  local dest="$parent/mtree"
  if [[ -d "$dest/.git" ]]; then
    return 0
  fi
  if [[ -e "$dest" ]]; then
    echo "cloud-install: $dest exists but is not a git checkout" >&2
    exit 1
  fi
  git clone https://github.com/5imonk/mtree.git "$dest"
}

is_eval_tree() {
  [[ -f "$1/Cargo.toml" ]] && grep -q 'name = "sdostream-clust-eval"' "$1/Cargo.toml"
}

if [[ "$(basename "$root")" == "sdo" ]] && is_eval_tree "$root"; then
  git -C "$root" fetch origin main
  git -C "$root" fetch origin eval/standalone
  if [[ ! -e "$parent/eval/.git" ]]; then
    git -C "$root" worktree add --detach "$parent/eval" HEAD
  fi
  git -C "$root" switch --detach origin/main
  eval_root="$parent/eval"
  lib_root="$root"
else
  eval_root="$root"
  lib_root="$parent/sdo"
  if [[ ! -d "$lib_root/.git" ]]; then
    git -C "$eval_root" fetch origin main
    git -C "$eval_root" worktree add --detach "$lib_root" origin/main
  fi
fi

clone_mtree

lib_real="$(realpath "$lib_root")"
eval_real="$(realpath "$eval_root")"
if [[ "$lib_real" == "$eval_real" ]]; then
  echo "cloud-install: library and eval checkout are the same directory ($lib_real)" >&2
  exit 1
fi
if [[ ! -d "$lib_root/crates/sdostream-clust" ]]; then
  echo "cloud-install: missing $lib_root/crates/sdostream-clust" >&2
  exit 1
fi

(cd "$lib_root" && cargo fetch --locked)
(cd "$eval_root" && cargo fetch --locked)
