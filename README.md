# SDO performance suite

Orphan branch `benches/standalone` with **only** Criterion benches and phase-profile tooling. The library lives in the main `sdo` tree (GitHub or a local sibling checkout).

Expected layout:

```
rust/
  sdo/          # library (main)
  sdo-benches/  # this worktree
  mtree/        # optional local patch
```

## Latest results (2026-11-08)

Measured against sibling checkouts **`sdo` `e41775a`** + **`mtree` `v2.0.0`** (`38b5d1f`), path deps + local mtree patch. Suite defaults: `n=10_000`, base `chunk=256`, `dim=32`, `x=5`, `rate=0.2`, IPW on, `chi=0.15` (clust).

| Artifact | Path |
|----------|------|
| Instant phases + M-Tree visits | [`out/phase_profile.md`](out/phase_profile.md), [`out/phase_profile.tsv`](out/phase_profile.tsv) |
| Criterion HTML | `target/criterion/report/index.html` |
| Criterion table dump | [`out/criterion_summary.md`](out/criterion_summary.md) |
| Interpretation / backlog | [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md), [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md) |
| `perf` status | [`out/perf_status.md`](out/perf_status.md) |

`out/` and `target/` are gitignored; regenerate with the commands below.

### Instant wall-clock (`k_rate`, `rate=0.2`, mean over seeds×repeats)

| kind | k | total_s | query% | density% | requery% | observe% | clust_fit% | q+req% |
|------|--:|--------:|-------:|---------:|---------:|---------:|-----------:|-------:|
| sdostream | 50 | 0.054 | 22 | 8 | 25 | 17 | — | 47 |
| sdostream | 200 | 0.125 | 17 | 36 | 18 | 9 | — | 35 |
| sdostream | 500 | 0.403 | 11 | 60 | 12 | 4 | — | 23 |
| sdostream-clust | 50 | 0.099 | 14 | 4 | 14 | 10 | 24 | 28 |
| sdostream-clust | 200 | 0.513 | 6 | 10 | 6 | 2 | **67** | 12 |
| sdostream-clust | 500 | 2.693 | 2 | 10 | 2 | 1 | **83** | 4 |

- **stream:** Density/IPW dominates at `k≥200`; Query+Requery shrinks with `k`.
- **clust:** ClustFit dominates at `k≥200`.
- Visits (stream k=200): ~28k queries / ~0.94M routing / ~0.83M leaves (see phase profile for full table).

### Criterion means (seed 42, `n=10_000`)

| Case | Mean |
|------|-----:|
| stream `k50` / `k200` / `k500` @ rate 0.2 | 60 / 147 / 388 ms |
| clust `k50` / `k200` / `k500` @ rate 0.2 | 111 / 536 ms / 2.39 s |
| stream chunk 256 / 512 / 2048 | 158 / 131 / 94 ms |
| clust chunk 256 / 512 / 2048 | 467 / 292 / 142 ms |
| batch `sdo_fit` k50/200/500 dim32 | 5.9 / 17.7 / 35.5 ms |
| batch `sdo_score` k50/200/500 dim32 | 7.7 / 20.4 / 37.1 ms |

Chunk `1` is pathological (stream ~4.6 s, clust ~82 s Criterion) — prefer `≥128`.

### `perf` / flamegraph

**Not refreshed on this machine** (`kernel.perf_event_paranoid=4`, no `CAP_PERFMON`). Attempted `cargo flamegraph` → *Failure to open any events for recording*.

Replacement for self-time attribution: Instant sections + M-Tree `routing`/`leaves` in `out/phase_profile.*`. Historical Aug-2026 `perf` symbols (mtree **v1**, incl. `Mutex::lock_contended`) live only under [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md) §3 and are **not** current for mtree 2.0.

When permissions allow:

```bash
./scripts/flamegraph_learn.sh stream
# or:
CARGO_PROFILE_BENCH_DEBUG=true cargo flamegraph \
  --bench stream -o out/flamegraph_stream.svg -- k200_rate0.2_seed42
perf report -i perf.data --stdio --no-children --percent-limit 1 | head -80
```

Details: [`FLAMEGRAPH.md`](FLAMEGRAPH.md).

## Dependency

Default in [`Cargo.toml`](Cargo.toml): path deps on `../sdo/crates/{sdo,sdostream,sdostream-clust}`.

Swap to GitHub if needed (commented in `Cargo.toml`). `mtree` is patched to `../mtree` like the eval crate.

## `target_sampling_rate` convention

The API field is **samples per time unit** (`> 0`), not a hard `[0,1]` bound. Benches call `learn(..., times = None)`, so timestamps are `0..n`. Per chunk then `batch_time ≈ chunk_size` and **`p ≈ rate`** (clamped to `[0,1]`). Swept rates `{0.05, 0.2, 0.5}` are therefore **approximate sample fractions**. Library default `2.0` means “sample almost everything” under this convention — do not treat it as 50%.

## Fixed defaults

| Param | Value |
|-------|-------|
| `n` | 10_000 |
| `rho` | 0.1 |
| `t` | 10_000 |
| base `chunk_size` | 256 |
| base `dim` | 32 |
| base `x` | 5 |
| base `chi` (clust) | 0.15 (relative) |
| IPW sampling | on (library default) |

## Criterion groups

| Bench | Group | Varies |
|-------|-------|--------|
| `stream` / `clust` | `*_k_rate` | `k∈{50,200,500}` × `rate∈{0.05,0.2,0.5}` × **seeds `{42,43,44}`** |
| `stream` / `clust` | `*_chunk` | `chunk_size∈{1,8,32,128,256,512,2048}` at `k=200`, `rate=0.2`, seed 42 |
| `clust` | `*_chi` | relative `chi∈{0.05,0.15,0.3}` × `k∈{50,200,500}`, seed 42 |
| `stream` / `clust` | `*_dim` | `dim∈{3,32}` at `k=200`, seed 42 |
| `stream` / `clust` | `*_x` | `x∈{3,5,10}` at `k=200`, seed 42 |
| `batch` | `sdo_fit` / `sdo_score` | `k∈{50,200,500}` × `dim∈{3,32}`, seed 42 |

### Seeds vs Criterion samples

- **Criterion samples** (default `sample_size=10`): repeated timing of the **same** config+data — measurement noise.
- **Seeds `{42,43,44}`** on the primary matrix: same hyperparameters, different RNG/data — **data/model variance**. IDs always include `seed…`. Aggregate as mean ± range over seeds for the same `(k, rate, …)`; never treat seeds as different hyperparameters.

## Commands

```bash
# Instant phase matrix (+ visits) → out/phase_profile.{md,tsv}
./scripts/run_phase_profile.sh
# or: cargo run --release --features profile --bin phase_profile

# Full Criterion matrix (slow) → target/criterion/report/index.html
./scripts/run_matrix.sh
# Filters:
cargo bench --bench stream -- sdostream_k_rate
cargo bench --bench clust -- sdostream_clust_chunk
cargo bench --bench batch -- sdo_fit

# Markdown dump of Criterion means → out/criterion_summary.md
python3 scripts/summarize_criterion.py
```

## Findings / ideas

- [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md) — Instant + Criterion interpretation; historical `perf` appendix only
- [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md) — backlog (not a roadmap)

## Relation to `main`

Library instrumentation (`features.profile`, `sdo::profile`) stays on `main` (zero-cost when off). This branch owns measurement harnesses and docs only.
