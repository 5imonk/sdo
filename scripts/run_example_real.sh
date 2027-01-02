#!/usr/bin/env bash
# Run sdostream-clust-eval on ../data/example, ../data/real, and ../data/external.
# ARFF files in those folders use --file (report: out/<rel>/<stem>/).
# Immediate subfolders with .arff files use --glob like run_synthetic.sh.
# Extra flags after the script name are forwarded to the binary (e.g. --k 50).
# Outlier cuts under external/ (SKAB, GECCO including ffill, SMD, PSM, SMAP, MSL, CalIt2 including calendar) need --task outlier from the caller.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DATA_DIR="${DATA_DIR:-$ROOT/../data}"
OUT_DIR="${OUT_DIR:-$ROOT/out}"

cd "$ROOT"
extra=()
if [[ "${WEIGHTED_SAMPLING:-1}" == "0" || "${WEIGHTED_SAMPLING:-}" == "false" ]]; then
  extra+=(--weighted-sampling false)
fi
if [[ "${WEIGHTED_OBSERVE:-0}" == "1" || "${WEIGHTED_OBSERVE:-}" == "true" ]]; then
  extra+=(--weighted-observe true)
fi
shopt -s nullglob

run_eval() {
  cargo run --release -- \
    --data-dir "$DATA_DIR" \
    --out-dir "$OUT_DIR" \
    "${extra[@]}" \
    "$@"
}

for top in example real external; do
  base="${DATA_DIR}/${top}"
  if [[ ! -d "$base" ]]; then
    echo "skip ${top}/ (missing: ${base})" >&2
    continue
  fi

  for dir in "$base"/*/; do
    name="$(basename "$dir")"
    files=("$dir"*.arff)
    if ((${#files[@]} == 0)); then
      echo "skip ${top}/${name} (no .arff)" >&2
      continue
    fi
    echo "=== ${top}/${name} (${#files[@]} files) ==="
    run_eval --glob "${top}/${name}/*.arff" "$@"
  done

  for arff in "$base"/*.arff; do
    rel="${top}/$(basename "$arff")"
    echo "=== ${rel} ==="
    run_eval --file "$rel" "$@"
  done
done
