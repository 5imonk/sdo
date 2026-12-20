#!/usr/bin/env bash
# Download the merged eval artifact into out/remote/<run-id>/.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
run_id="${1:?usage: pull_ci.sh <github-run-id>}"
dest="$root/out/remote/$run_id"
mkdir -p "$dest"
gh run download "$run_id" --repo "${SDO_EVAL_REPO:-5imonk/sdo}" --name eval-merged --dir "$dest"
python3 "$root/scripts/recover_ci_scenario.py" "$dest" "$run_id" || true
echo "merged report: $dest"
