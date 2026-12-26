#!/usr/bin/env bash
# Download the merged eval artifact into the catalog with place remote.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
run_id="${1:?usage: pull_ci.sh <github-run-id>}"
tmp="$root/out/remote/$run_id"
mkdir -p "$tmp"
gh run download "$run_id" --repo "${SDO_EVAL_REPO:-5imonk/sdo}" --name eval-merged --dir "$tmp"
python3 "$root/scripts/recover_ci_scenario.py" "$tmp" "$run_id" || true
python3 "$root/scripts/merge_ci_shards.py" --normalize "$tmp"
python3 - "$root" "$tmp" "$run_id" <<'PY'
import json, shutil, sys
from pathlib import Path
root, tmp, run_id = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
out = root / "out"
def mark(path: Path):
    if not path.is_file():
        return
    doc = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(doc, dict):
        doc["place"] = "remote"
        doc["ci_run_id"] = run_id
        path.write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
kind = "runs"
if any(tmp.rglob("search.json")) or (tmp / "search.csv").is_file():
    kind = "searches"
elif any(tmp.rglob("experiment.json")):
    kind = "experiments"
dest = out / kind / run_id
if dest.exists():
    shutil.rmtree(dest)
shutil.copytree(tmp, dest)
for name in ("run.json", "search.json", "experiment.json"):
    mark(dest / name)
    for nested in dest.rglob(name):
        mark(nested)
print(f"merged report: {dest}")
PY
