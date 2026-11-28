#!/usr/bin/env bash
# RkNN replace / refresh report → out/rknn_replace.csv
set -euo pipefail
cd "$(dirname "$0")/.."
cargo run --release --bin rknn_report "$@"
