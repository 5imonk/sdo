# SDO — Sparse Data Observers

Rust implementation of **SDO** (Sparse Data Observers) for outlier detection and ranking, based on low-density observer models ([Iglesias et al., ICDMW 2018](https://doi.org/10.1109/ICDMW.2018.00140)). The core is optimized for batch scoring and streaming-style application: after `fit`, new points are scored against a compact observer model via an [M-Tree](https://github.com/5imonk/mtree), not against the full training set.

**Architecture** (types, modules, data flow, RkNN graphs): see [ARCHITECTURE.md](ARCHITECTURE.md).  
**Agent / contributor notes:** see [AGENTS.md](AGENTS.md).

## Features

- **Eager learner**: train once, score many points with `O(log k)` k-NN per sample (M-Tree)
- **Parallel** training and scoring (`rayon`)
- **Filtered active k-NN** at scoring time: search until `m = ⌈x/2⌉` **active** neighbors; score is the `m`-th active distance; optional M-Tree seed hint
- **Idle observers** via fraction `ρ`: `k_idle = ⌊ρ·k⌋`, active set by observation count
- **Materialised kNN graphs** (mtree ≥ 2.1): All-Live graph (`k_max = x`) always; Active-RkNN graph when clustering enables `χ` (`k_max = reach`)
- **Selective cutoffs / batch patch**: after replace, density/graph cutoffs refresh via reverse-kNN affected sets; chunk `nearest` lists are patched before falling back to full re-query
- **SDOstream** — streaming outlier detection ([dSalmon](https://github.com/CN-TU/dSalmon) `SDOstream.h`), optional complementarity IPW
- **SDOstream-clust** — streaming clustering on observers (`crates/sdostream-clust`)

## Project layout

```
sdo/
├── crates/sdo/              # Batch SDO + shared SdoModel / TreeIndex
├── crates/sdostream/        # Streaming SDOstream (uses sdo)
├── crates/sdostream-clust/  # Streaming clustering (uses sdostream)
├── ARCHITECTURE.md
├── AGENTS.md
└── Cargo.toml               # workspace
```

**Evaluation** (ARFF reports for `sdostream-clust`) lives on the orphan branch `eval/standalone` in a sibling worktree, e.g. `../sdo-eval`.

**Benchmarks / profiling harness** live on the orphan branch `benches/standalone` in a sibling worktree, e.g. `../sdo-benches`. The optional library `profile` feature stays here; Criterion suites and phase-profile tooling do not.

### Crates (short)

**`sdo` (batch):** `SdoConfig` carries `k`, `x`, `rho`, `n_features`, `seed`; `SdoModel::new` builds an empty M-Tree with an All-Live kNN graph (`k_max = x`). Observer coords are the M-Tree key, counts the value; stable `ObserverIndex` maps to `EntryId`. `fit` samples observers and counts; `score_samples` warms the active/idle cutoff then scores in parallel.

**`sdostream` (streaming):** `SdoStreamModel { core: SdoModel, stream_meta, fading, rank_cache, cutoff? }` — starts with a **full** model of `k` observers (`InitialModelSpec`). Quality for replace is faded `obs_count/age`. Batch `learn`: **query → sample/replace → patch/re-query → observe → predict → batch age**. Optional scalar `CutoffCache` for density (IPW) and graph ranks (`χ` from clustering). Defaults: IPW sampling **on**, IPW observe **off**.

**`sdostream-clust`:** `SdoStreamClustModel` wraps the stream model with `ClusterGraph` + label state. On construction it enables the stream `CutoffCache` with `χ` and the Active-RkNN graph (`k_max = reach`). Graph cutoff = χ-th **active** neighbor distance. Candidate edges are pairs that appear in at least one `reach`-list (`reach = min(χ + buffer, n_active − 1)`, buffer `0` when `ζ = 1`). An edge also needs `d < final` on both sides, with `final = ζ · graph_cutoff + (1 − ζ) · median(χ neighbor graph cutoffs)`. Iterative DFS components of size ≥ `e` (default `3`) become semantic labels.

| Crate | Modules |
|-------|---------|
| `sdo` | `config`, `error`, `model`, `observer`, `score`, `search`, `train`, `tree_index` (+ `profile` feature) |
| `sdostream` | `batch`, `complementarity`, `config`, `cutoff`, `error`, `init`, `learn`, `model`, `observer`, `pipeline`, `rank_cache`, `sampler`, `search`, `stream` |
| `sdostream-clust` | `batch`, `config`, `cutoff` (`ClusterGraph`), `error`, `label`, `learn`, `model`, `pipeline`, `stream` |

## Requirements

- Rust (stable) and Cargo
- Sibling checkout **[mtree](https://github.com/5imonk/mtree)** at `../mtree` (workspace dep: `path = "../mtree"`, currently **2.1.1** with Live + Active RkNN graphs)

## Quick start

```rust
use sdo::{fit, score_samples, SdoConfig};

let config = SdoConfig::new(50, 5, 0.3, 32, 42);
let mut model = fit(&data, n_rows, n_cols, &config)?;
let scores = score_samples(&mut model, &data, n_rows, n_cols)?;
```

### SDOstream (streaming)

SDOstream always starts with a **full model** of exactly `k` observers. By default they are random points in `[0, 1]^d` at `t0 = 0` with random observation counts in `[0, 1)`.

```rust
use sdostream::{SdoStream, SdoStreamConfig};

let config = SdoStreamConfig::new(50, 5, 0.1, 42, 10_000.0, 32);
let mut stream = SdoStream::new(config)?;
let outcomes = stream.learn(&data, n_rows, times)?; // times: Option<&[f64]>
let scores_only = stream.score(&data, n_rows)?;
```

| Parameter | Meaning |
|-----------|---------|
| `k` | Number of observers (fixed; sampling replaces worst) |
| `x` | Nearest observers for scoring / observe; Live-graph `k_max` |
| `t` | Memory length `T`; fading `f = exp(-1/T)` |
| `n_features` | Input dimension (required at construction) |
| `t0` / `InitialModelSpec` | Initial observer time, points, counts |
| `target_sampling_rate` | Target samples per time unit (default `2.0`) |
| `rho` | Fraction of idle observers |
| `importance_weighted_sampling` | Complementarity IPW for sample keys (default **true**) |
| `sample_repair` | Mid-batch `w(p)` repair: `Full` (default), `Candidate`, or `Frozen` |
| `importance_weighted_observe` | Weight observe increments by `w(o)` (default **false**) |
| `neutral_ratio` / `max_weight` | IPW curve (`1.0` / `2.0`) |
| `outlier_ref_prob` / `outlier_ref_ratio` | Relative score equals `outlier_ref_prob` at this multiple of the active-`x` cutoff (`0.5` / `5.0`). One scale `γ`; keep the probability fixed when tuning the ratio |
| `complementarity_ratio_agg` | Aggregate for `r = agg(d/cutoff_x)` (default geometric mean) |

## Parameters (batch `sdo`)

| Parameter | Meaning |
|-----------|---------|
| `k` | Number of observer points (random sample from training data) |
| `x` | Neighbors for counting / scoring (typically 3–10); Live kNN-graph size |
| `n_features` | Input dimension (`fit` / `score_samples` validate width) |
| `rho` | Idle fraction: `k_idle = ⌊ρ·k⌋`, `n_active = k - k_idle` (≈ 0.3 in the paper) |
| `seed` | Reproducible observer selection |

After training, observers are sorted by observation count (descending), tie-break by smaller `observer_index`. An observer is **active** if it ranks above the first idle slot.

## Build & test

```bash
cargo test -p sdo
cargo test -p sdostream
cargo test -p sdostream-clust
cargo build -p sdo --release
# optional phase profiling (propagates mtree/knn_stats):
cargo test -p sdostream --features profile
```

## Algorithm (summary)

1. **Training**: Sample `k` observers from `S`; for each point, find `x` nearest observers and increment counts `P(j)`.
2. **Idle marking**: `k_idle = ⌊ρ·k⌋`; sort by `P(j)` desc; first `n_active` are active.
3. **Application**: Filtered k-NN until `m = ⌈x/2⌉` **active** observers; score = the `m`-th active distance.
4. **Streaming extras**: replace worst by faded `obs_count/age`; maintain Live (and optionally Active) kNN graphs; invalidate density/graph cutoffs only for RkNN-affected observers; patch batch `nearest` after replace when possible.

## Dependencies

- **[mtree](https://github.com/5imonk/mtree)** — M-Tree (Euclidean L2); workspace path `../mtree` (≥ 2.1.1 for Live/Active RkNN)
- `sdostream` → `sdo`; `sdostream-clust` → `sdostream`
- `rayon`, `rand`, `rand_chacha`, `thiserror`

**License note:** `mtree` and this project are LGPL-3.0.

## Tests

```bash
cargo test -p sdo
cargo test -p sdo --test integration
cargo test -p sdostream
cargo test -p sdostream --test integration
cargo test -p sdostream-clust
```

Details: [crates/sdo/tests/README.md](crates/sdo/tests/README.md), [crates/sdostream/tests/README.md](crates/sdostream/tests/README.md).

## References

- F. Iglesias Vázquez, T. Zseby, A. Zimek, *Outlier Detection Based on Low Density Models*, IEEE ICDM Workshops, 2018.
- A. Hartl, F. Iglesias, T. Zseby, *SDOstream: Low-Density Models for Streaming Outlier Detection*, ESANN 2020.
- [CN-TU/dSalmon](https://github.com/CN-TU/dSalmon) reference C++ implementation.
