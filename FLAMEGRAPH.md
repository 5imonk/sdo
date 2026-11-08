# Flamegraph / perf

## Status (2026-11-08)

Fresh `perf` / flamegraph **not available** in the last measurement environment
(`perf_event_paranoid=4`). See [`out/perf_status.md`](out/perf_status.md).

Use Criterion + Instant phase profile (incl. M-Tree visit counters) instead — numbers
are in [`README.md`](README.md) § Latest results and [`out/phase_profile.md`](out/phase_profile.md).

```bash
cargo run --release --features profile --bin phase_profile
./scripts/run_matrix.sh
python3 scripts/summarize_criterion.py
```

## Flamegraph (optional, needs permissions)

Needs [`cargo-flamegraph`](https://github.com/flamegraph-rs/flamegraph) and `perf`
(`CAP_PERFMON` / lower `kernel.perf_event_paranoid`).

```bash
mkdir -p out
CARGO_PROFILE_BENCH_DEBUG=true cargo flamegraph \
  --bench stream \
  -o out/flamegraph_stream.svg \
  -- k200_rate0.2_seed42
```

Or [`scripts/flamegraph_learn.sh`](scripts/flamegraph_learn.sh).

## `perf report`

Only after a successful flamegraph / `perf record` run:

```bash
perf report -i perf.data --stdio --no-children --percent-limit 1 | tee out/perf_report.txt | head -80
```

Self-time is fragmented across leaf symbols; use Instant sections for phase shares,
visit counters for tree work, and flamegraphs for stack width when `perf` works.

Do **not** treat the Aug-2026 / mtree-v1 symbol table in [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md) §3 as current for mtree 2.0.
