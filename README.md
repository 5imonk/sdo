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
- Sibling checkout **[mtree](https://github.com/5imonk/mtree)** at `../mtree` (workspace dep: `path = "../mtree"`, currently **2.1.2** with Live + Active RkNN graphs and batched queries)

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

| Parameter | Default | Meaning |
|-----------|---------|---------|
| `k` | required | Number of observers (fixed; sampling replaces the worst) |
| `x` | required | Nearest observers for scoring and observe; live-graph `k_max` |
| `rho` | required | Idle fraction: `k_idle = ⌊ρ·k⌋` |
| `seed` | required | RNG for the initial model and sampling |
| `t` | required | Memory length `T`; fading `f = exp(-1/T)` |
| `n_features` | required | Input dimension |
| `batch_mode` | `Incremental` | `Incremental`, or `Parallel { chunk_size }` |
| `initial` | random in `[0, 1]^d` at `t0 = 0` | `InitialModelSpec`: time, points, counts |
| `target_sampling_rate` | `2.0` | Target samples per time unit |
| `importance_weighted_sampling` | `true` | Complementarity IPW for sample keys (`w(p)`) |
| `sample_repair` | `Full` | Mid-batch `w(p)` repair: `Full`, `Candidate`, or `Frozen` |
| `importance_weighted_observe` | `false` | Observe hits use `w(o)` instead of `+1` |
| `sample_curve` / `observe_curve` | unset | Optional `neutral_ratio`, `max_weight`, `ratio_agg`. A curve with no field set copies the other; if both are unset both use `1.0`, `2.0`, geometric mean. `with_neutral_ratio`, `with_max_weight`, and `with_complementarity_ratio_agg` set the field on both curves |
| `outlier_score_mode` | `Both` | `Both`, `Absolute`, or `Relative` |
| `absolute_outlier_agg` | median | Aggregate of active-neighbor distances |
| `relative_outlier_agg` | geometric mean | Aggregate of `d / cutoff` for the relative score |
| `outlier_ref_prob` | `0.5` | Relative score at `outlier_ref_ratio` times the active-`x` cutoff. Together with that ratio this is one scale `γ`; keep the probability fixed when tuning |
| `outlier_ref_ratio` | `5.0` | Multiple of the active-`x` cutoff at which the relative score equals `outlier_ref_prob` |

Sampling and repair: [SAMPLE.md](crates/sdostream/docs/SAMPLE.md). Scores: [PREDICT.md](crates/sdostream/docs/PREDICT.md).

### SDOstream-clust

`SdoStreamClustConfig::new` takes the stream arguments plus `chi` and `zeta`. Stream defaults above apply unchanged.

| Parameter | Default | Meaning |
|-----------|---------|---------|
| `chi` | required | Graph rank: proportion in `(0, 1]` → `max(3, ⌊chi·k⌋)`, or an integer `≥ 3` |
| `zeta` | required | Mix in `[0, 1]`: `final = ζ · graph_cutoff + (1 − ζ) · neighbor median` |
| `chi_buffer` | `1.0` | Extra active-graph ranks past `χ` (fraction in `(0, 1)` or an integer count `≥ 0`). Effective buffer is `0` when `ζ = 1` |
| `e` | `3` | Minimum DFS component size for a cluster |
| `label_outliers` | `true` | Replace the cluster label with `-1` when the relative score is `> 0.5` |
| `weight_labels_by_fit` | `true` | Weight each observer's label mass by fit `1 − p`. Ignored when `outlier_score_mode` is `Absolute` (`validate` warns) |

Graph: [CLUSTER.md](crates/sdostream-clust/docs/CLUSTER.md). Point labels: [PREDICT.md](crates/sdostream-clust/docs/PREDICT.md).

## Parameters (batch `sdo`)

| Parameter | Default | Meaning |
|-----------|---------|---------|
| `k` | required | Number of observer points (random sample from training data) |
| `x` | required | Neighbors for counting and scoring (typically 3–10); live kNN-graph size |
| `rho` | required | Idle fraction: `k_idle = ⌊ρ·k⌋`, `n_active = k - k_idle` (≈ 0.3 in the paper) |
| `n_features` | required | Input dimension (`fit` / `score_samples` validate width) |
| `seed` | required | Reproducible observer selection |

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

- **[mtree](https://github.com/5imonk/mtree)** — M-Tree (Euclidean L2); workspace path `../mtree` (≥ 2.1.2 for Live/Active RkNN and batched queries)
- `sdostream` → `sdo`; `sdostream-clust` → `sdostream`
- `rayon`, `rand`, `rand_chacha`, `thiserror`

## License

These crates and [`mtree`](https://github.com/5imonk/mtree) are free software under the GNU Lesser General Public License, version 3 only (`LGPL-3.0-only`). Copyright 2024-2026 Simon Konzett. The license text is [LICENSE](LICENSE). The GNU General Public License version 3 is [COPYING](COPYING). Origin and the dSalmon / mtree lineage are in [NOTICE](NOTICE). There is no warranty.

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
