# SDO performance suite

Orphan branch `benches/standalone` with Criterion benches, a reduced Gungraun/Callgrind suite, and phase-profile tooling. The library lives in the main `sdo` tree (GitHub or a local sibling checkout).

Expected layout:

```
rust/
  sdo/          # library (main)
  sdo-benches/  # this worktree
  mtree/        # optional local patch
```

## Latest results (2026-11-28)

Measured against sibling checkouts **`sdo` `5031147`** (`feature/mtree-rknn-2.1.1`) + **`mtree` `v2.1.1`**, path deps. Suite defaults: `n=10_000`, base `chunk=256`, `dim=32`, `x=5`, `rate=0.2`, IPW on, `chi=0.15` (clust).

`learn` / `fit` build the All-Live kNN graph (`k_max = x`). Clustering also enables Active-RkNN (`k_active = effective_chi`). Replace invalidates cutoffs only for the RkNN affected set; density and graph cutoffs read the materialised neighbour list first. There is no separate profile section for that cost — it sits inside Sample/Replace and Density. `rknn_report` isolates it (model size `k`, no full `n` learn).

| Artifact | Path |
|----------|------|
| Instant phases + M-Tree visits | [`out/phase_profile.md`](out/phase_profile.md), [`out/phase_profile.tsv`](out/phase_profile.tsv) |
| Criterion HTML | `target/criterion/report/index.html` |
| Criterion table dump | [`out/criterion_summary.md`](out/criterion_summary.md) |
| Callgrind table dump | [`out/callgrind_summary.md`](out/callgrind_summary.md) |
| Interpretation / backlog | [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md), [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md) |
| `perf` status | [`out/perf_status.md`](out/perf_status.md) |
| RkNN replace / refresh | [`out/rknn_replace.csv`](out/rknn_replace.csv) |
| Viz Hub | [`viz/`](viz/) (`python3 -m http.server 8765`, dann `http://localhost:8765/viz/`) |

`out/` and `target/` are gitignored; regenerate with the commands below.

### Instant wall-clock (`k_rate`, `rate=0.2`, mean over seeds×repeats)

| kind | k | total_s | query% | density% | requery% | observe% | clust_fit% | q+req% |
|------|--:|--------:|-------:|---------:|---------:|---------:|-----------:|-------:|
| sdostream | 50 | 0.079 | 12 | 0.4 | 19 | 11 | — | 31 |
| sdostream | 200 | 0.136 | 14 | 0.9 | 11 | 8 | — | 25 |
| sdostream | 500 | 0.259 | 12 | 1.1 | 5 | 5 | — | 18 |
| sdostream-clust | 50 | 0.148 | 9 | 0.2 | 13 | 7 | 6 | 22 |
| sdostream-clust | 200 | 0.470 | 5 | 0.3 | 4 | 2 | 16 | 9 |
| sdostream-clust | 500 | 0.844 | 4 | 0.4 | 2 | 2 | **43** | 6 |

- **stream:** Sample/Replace (includes graph maintenance) is 49–63%. Density fell below 2% because cutoffs are O(1) graph lookups. Query+Requery shrinks with `k`. Stream `k=200`: 10k queries / ~0.52M routing / ~0.45M leaves — density no longer issues extra kNN searches.
- **clust:** At `k=200` Sample leads (66%). ClustFit is the largest single slice again at `k=500` (43%), down from the 80%+ seen on mtree 2.0.
- Chunk `1` in the phase profile: stream 2.3 s, clust 20 s. Still prefer `≥128`.

### RkNN replace (model size `k`, median µs)

1 warmup + 5 rounds, dim 32, seed 42. `refresh_graph` fills a cold cutoff cache from the materialised graph (stream: density of every observer; clust: active-graph χ). `refresh_knn` does the same work with forward kNN. `stale_*` counts observers with no cache entry after one replace (including the new observer). Stream has no graph χ, so `stale_graph = 0`.

| kind | k | x | replace µs | graph µs | knn µs | stale density | stale graph |
|------|--:|--:|----------:|---------:|-------:|--------------:|------------:|
| stream | 50 | 5 | 21 | 6 | 92 | 2 | 0 |
| stream | 50 | 10 | 68 | 5 | 123 | 11 | 0 |
| stream | 200 | 5 | 82 | 22 | 1065 | 5 | 0 |
| stream | 200 | 10 | 161 | 21 | 1300 | 12 | 0 |
| stream | 500 | 5 | 154 | 59 | 5681 | 4 | 0 |
| stream | 500 | 10 | 388 | 71 | 7688 | 9 | 0 |
| clust | 50 | 5 | 108 | 16 | 217 | 14 | 17 |
| clust | 50 | 10 | 115 | 16 | 209 | 13 | 17 |
| clust | 200 | 5 | 320 | 67 | 3723 | 14 | 33 |
| clust | 200 | 10 | 782 | 99 | 4052 | 40 | 57 |
| clust | 500 | 5 | 1059 | 166 | 21135 | 25 | 75 |
| clust | 500 | 10 | 2651 | 254 | 20307 | 71 | 119 |

Graph refresh stays well below forward kNN, and one replace invalidates only a small slice of the observers.

### Criterion

The full matrix (`./scripts/run_matrix.sh`, including `rknn`) was not re-run. `python3 scripts/summarize_criterion.py` dumps the last local `target/criterion` into `out/criterion_summary.md` and `out/criterion_summary.csv`. That tree is still the mtree 2.0 run (2026-11-08); the hub shows those old means and says so.

Phase-profile chunk `1` on mtree 2.1 is stream 2.3 s, clust 20 s. Prefer `≥128`. The old Criterion figures (~4.6 s / ~82 s) are the mtree 2.0 run.

### `perf` / flamegraph

**Not refreshed on this machine** (`kernel.perf_event_paranoid=4`, no `CAP_PERFMON`). Attempted `cargo flamegraph` → *Failure to open any events for recording*.

Replacement for self-time attribution: Instant sections + M-Tree `routing`/`leaves` in `out/phase_profile.*`. Historical Aug-2026 `perf` symbols (mtree **v1**, incl. `Mutex::lock_contended`) live only under [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md) §3 and are **not** current for mtree 2.1.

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
| `batch` | `sdo_fit` / `sdo_score` | `k∈{50,200,500}` × `dim∈{3,32}`, seed 42. `fit` builds the All-Live graph |
| `rknn` | `rknn_replace` / `rknn_refresh_graph` / `rknn_refresh_knn` | model size `k∈{50,200,500}` × `x∈{5,10}`, dim 32, seed 42. Clust also uses `chi=0.15` (Active-RkNN). No `n=10_000` learn |

### Seeds vs Criterion samples

- **Criterion samples** (default `sample_size=10`): repeated timing of the **same** config+data — measurement noise.
- **Seeds `{42,43,44}`** on the primary matrix: same hyperparameters, different RNG/data — **data/model variance**. IDs always include `seed…`. Aggregate as mean ± range over seeds for the same `(k, rate, …)`; never treat seeds as different hyperparameters.

## Callgrind / Gungraun

Criterion remains the wall-clock source (including chunk scaling and seed variance). The Callgrind suite records deterministic instruction and cache counts for a **reduced** matrix: seed `42`, default `chunk=256`, no `baseline`. `learn` / `fit` / `score` run with **`RAYON_NUM_THREADS=1`** so counts stay comparable across machines. Gungraun clears the process environment, so that pin lives in the bench config.

Callgrind IDs use underscores (`k200_rate0_2_seed42`) because bench ids must be Rust identifiers. Criterion keeps the dotted form (`k200_rate0.2_seed42`).

Needs Valgrind (`valgrind` in `PATH`) and `gungraun-runner` (`cargo install gungraun-runner --version 0.20.1`). The benches sit behind `--features callgrind`, so `./scripts/run_matrix.sh` stays Criterion-only.

| Bench | Groups |
|-------|--------|
| `callgrind_stream` | `k_rate` (`k` × `rate`), `dim`, `x` |
| `callgrind_clust` | `k_rate`, `chi`, `dim`, `x` |
| `callgrind_batch` | `sdo_fit` / `sdo_score` (`k` × `dim`) |
| `callgrind_rknn` | `replace` / `refresh_graph` / `refresh_knn` |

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

# Markdown + CSV dump of Criterion means → out/criterion_summary.{md,csv}
python3 scripts/summarize_criterion.py

# Reduced Callgrind suite (needs valgrind + gungraun-runner) → target/gungraun/
./scripts/run_callgrind.sh
# Filters:
cargo bench --features callgrind --bench callgrind_stream -- sdostream_k_rate
python3 scripts/summarize_gungraun.py   # → out/callgrind_summary.{md,csv}

# RkNN replace vs graph refresh vs forward kNN → out/rknn_replace.csv
./scripts/run_rknn_report.sh

# Viz hub (phases, Criterion, RkNN)
python3 -m http.server 8765
# Browser: http://localhost:8765/viz/
```

## Findings / ideas

- [`PROFILE_FINDINGS.md`](PROFILE_FINDINGS.md) — Instant + Criterion interpretation; historical `perf` appendix only
- [`OPTIMIZATION_IDEAS.md`](OPTIMIZATION_IDEAS.md) — backlog (not a roadmap)

## Relation to `main`

Library instrumentation (`features.profile`, `sdo::profile`) stays on `main` (zero-cost when off). This branch owns measurement harnesses and docs only.
