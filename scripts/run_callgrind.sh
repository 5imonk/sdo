#!/usr/bin/env bash
# Run the reduced Gungraun/Callgrind suite (RAYON_NUM_THREADS=1).
# Extra args after an optional filter are passed to the Gungraun runner.
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v valgrind >/dev/null 2>&1; then
  echo "valgrind not found in PATH (needed for Gungraun/Callgrind)" >&2
  exit 1
fi

if ! command -v gungraun-runner >/dev/null 2>&1; then
  echo "gungraun-runner not found in PATH (cargo install gungraun-runner --version 0.20.1)" >&2
  exit 1
fi

FILTER="${1:-}"
shift || true

BENCHES=(--bench callgrind_stream --bench callgrind_clust --bench callgrind_batch --bench callgrind_rknn)
SAVE=(--save-summary=json)

if [[ -n "$FILTER" ]]; then
  cargo bench --features callgrind "${BENCHES[@]}" -- "${SAVE[@]}" "$FILTER" "$@"
else
  cargo bench --features callgrind "${BENCHES[@]}" -- "${SAVE[@]}" "$@"
fi

echo "Summaries: target/gungraun/**/summary.json"
echo "Dump: python3 scripts/summarize_gungraun.py"
