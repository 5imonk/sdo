#!/usr/bin/env bash
# Run Criterion groups (release). Extra args are passed to cargo bench.
set -euo pipefail
cd "$(dirname "$0")/.."

FILTER="${1:-}"
shift || true

if [[ -n "$FILTER" ]]; then
  cargo bench --bench stream --bench clust --bench batch --bench rknn -- "$FILTER" "$@"
else
  cargo bench --bench stream --bench clust --bench batch --bench rknn "$@"
fi

echo "HTML: target/criterion/report/index.html"
