# Flamegraph / perf

Prefer Criterion wall-clock + Instant phase profile when `perf` permissions are missing:

```bash
cargo run --release --features profile --bin phase_profile
```

## Flamegraph (optional)

Needs [`cargo-flamegraph`](https://github.com/flamegraph-rs/flamegraph) and `perf` (`CAP_PERFMON` / `kernel.perf_event_paranoid`).

```bash
mkdir -p out
CARGO_PROFILE_BENCH_DEBUG=true cargo flamegraph \
  --bench stream \
  -o out/flamegraph_stream.svg \
  -- k200_rate0.2_seed42
```

Or [`scripts/flamegraph_learn.sh`](scripts/flamegraph_learn.sh).

## `perf report`

```bash
# After a flamegraph / perf record run:
perf report -i perf.data --stdio --no-children --percent-limit 1 | head -80
```

Self-time is fragmented across leaf symbols; use Instant sections for phase shares and flamegraphs for stack width.
