#!/usr/bin/env bash
# Run experiments 1–3 with the same hyperparameters and RNG seed.
# Extra flags are forwarded to every experiment.py (e.g. --p1 0.9 --m 5).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PYTHON="${PYTHON:-python3}"
SEED="${SEED:-42}"
OUTDIR="${OUTDIR:-$ROOT/experiments}"

COMMON=(
  --n "${N:-5000}"
  --p1 "${P1:-0.8}"
  --p2 "${P2:-0.2}"
  --k "${K:-50}"
  --x "${X:-3}"
  --rho "${RHO:-0.2}"
  --m "${M:-10}"
  --p "${P:-25}"
  --seed "$SEED"
)

mkdir -p "$OUTDIR"

echo "shared seed=$SEED  args: ${COMMON[*]} $*" >&2

run_one() {
  local name="$1" script="$2" out="$3"
  shift 3
  echo "=== $name ===" >&2
  "$PYTHON" "$script" "${COMMON[@]}" "$@" --out "$out"
}

run_one "experiment 1 ipw_sampling" \
  "$ROOT/experiments/ipw_sampling/experiment.py" \
  "$OUTDIR/exp1_ipw_sampling.png" \
  "$@"

run_one "experiment 2 ipw_nn_sampling" \
  "$ROOT/experiments/ipw_nn_sampling/experiment.py" \
  "$OUTDIR/exp2_ipw_nn_sampling.png" \
  "$@"

run_one "experiment 3 unweighted_hits" \
  "$ROOT/experiments/unweighted_hits/experiment.py" \
  "$OUTDIR/exp3_unweighted_hits.png" \
  "$@"

echo "wrote $OUTDIR/exp1_ipw_sampling.png" >&2
echo "wrote $OUTDIR/exp2_ipw_nn_sampling.png" >&2
echo "wrote $OUTDIR/exp3_unweighted_hits.png" >&2
