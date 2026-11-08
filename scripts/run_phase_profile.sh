#!/usr/bin/env bash
# Instant phase profile → out/phase_profile.{tsv,md}
set -euo pipefail
cd "$(dirname "$0")/.."
cargo run --release --features profile --bin phase_profile "$@"
