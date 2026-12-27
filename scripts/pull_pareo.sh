#!/usr/bin/env bash
# Download a Pareo study into out/pareo/<run-id>/ for Reports → Pareo.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
exec python3 "$root/scripts/pull_pareo.py" "$@"
