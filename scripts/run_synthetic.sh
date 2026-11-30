#!/usr/bin/env bash
# Run sdostream-clust-eval on every immediate subfolder of ../data/synthetic/.
# Extra flags after the script name are forwarded to the binary (e.g. --k 50).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DATA_DIR="${DATA_DIR:-$ROOT/../data}"
OUT_DIR="${OUT_DIR:-$ROOT/out}"
SYN="${DATA_DIR}/synthetic"

if [[ ! -d "$SYN" ]]; then
  echo "missing synthetic data directory: $SYN" >&2
  exit 1
fi

cd "$ROOT"
extra=()
if [[ "${WEIGHTED_SAMPLING:-1}" == "0" || "${WEIGHTED_SAMPLING:-}" == "false" ]]; then
  extra+=(--weighted-sampling false)
fi
if [[ "${WEIGHTED_OBSERVE:-0}" == "1" || "${WEIGHTED_OBSERVE:-}" == "true" ]]; then
  extra+=(--weighted-observe true)
fi
shopt -s nullglob

for dir in "$SYN"/*/; do
  name="$(basename "$dir")"
  files=("$dir"*.arff)
  if ((${#files[@]} == 0)); then
    echo "skip synthetic/${name} (no .arff)" >&2
    continue
  fi
  echo "=== synthetic/${name} (${#files[@]} files) ==="
  cargo run --release -- \
    --data-dir "$DATA_DIR" \
    --out-dir "$OUT_DIR" \
    --glob "synthetic/${name}/*.arff" \
    --no-viz \
    "${extra[@]}" \
    "$@"
done
