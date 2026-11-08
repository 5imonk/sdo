#!/usr/bin/env bash
# Optional flamegraph for parallel learn (needs cargo-flamegraph + perf permissions).
# Example: ./scripts/flamegraph_learn.sh stream
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET="${1:-stream}"
OUT="out/flamegraph_${TARGET}.svg"
mkdir -p out

# Drive via a short Criterion filter so the binary exists after build.
cargo bench --bench "$TARGET" --no-run

echo "Recording flamegraph → $OUT"
echo "If this fails with CAP_PERFMON, use: cargo run --release --features profile --bin phase_profile"
CARGO_PROFILE_BENCH_DEBUG=true cargo flamegraph \
  --bench "$TARGET" \
  -o "$OUT" \
  -- --bench sdostream_k_rate/k50_rate0.05_seed42 \
  || CARGO_PROFILE_BENCH_DEBUG=true cargo flamegraph \
    --bench "$TARGET" \
    -o "$OUT" \
    -- k50_rate0.05_seed42
