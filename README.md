# SDO — Sparse Data Observers

Rust implementation of **SDO** (Sparse Data Observers) for outlier detection and ranking, based on low-density observer models ([Iglesias et al., ICDMW 2018](https://doi.org/10.1109/ICDMW.2018.00140)). The core is optimized for batch scoring and streaming-style application: after `fit`, new points are scored against a compact observer model via an [M-Tree](https://github.com/5imonk/mtree), not against the full training set.

**Architecture** (types, modules, data flow): see [ARCHITECTURE.md](ARCHITECTURE.md).

## Features

- **Eager learner**: train once, score many points with `O(log k)` k-NN per sample (M-Tree)
- **Parallel** training and scoring (`rayon`)
- **Filtered active k-NN** at scoring time: search until `m = ⌈x/2⌉` **active** neighbors (`oversampling_x` is currently `x`); score is the `m`-th active distance
- **Idle observers** via fraction `ρ`: `k_idle = ⌊ρ·k⌋`, active observers sorted by observation count
- **SDOstream** — streaming outlier detection ([dSalmon](https://github.com/CN-TU/dSalmon) `SDOstream.h`)
- **SDOstream-clust** — streaming clustering on observers (`crates/sdostream-clust`)

## Project layout

```
sdo/
├── crates/sdo/              # Rust library (batch SDO + shared SdoModel)
├── crates/sdostream/        # Rust library (streaming SDOstream, uses sdo)
├── crates/sdostream-clust/  # Rust library (streaming clustering, uses sdostream)
└── Cargo.toml               # workspace
```

**Evaluation** (ARFF reports for `sdostream-clust`) lives on the orphan branch `eval/standalone` in a sibling worktree, e.g. `../sdo-eval`. It depends on this library via path or GitHub.


**`sdo`** (batch): `SdoConfig` carries `k`, `x`, `rho`, `n_features`, `seed`; `SdoModel::new(&config)` builds the empty M-Tree model. Observer coords live in the M-Tree key, observation counts in the value; stable `ObserverIndex` values and `HashMap`s map to tree handles. `fit` validates that data width matches `n_features` (does not overwrite it).

**`sdostream`** (streaming): `SdoStreamModel { core: SdoModel, stream_meta, fading }` — starts with a **full initial model** of `k` observers (see `InitialModelSpec`). Each observer has **obs_count** (fit-driven, in the M-Tree) and **age** (theoretical stream exposure, batch-updated). Worst-observer sampling minimizes **obs_count/age** (both faded to the row time). Batch `learn` per chunk: **query** → **sample/replace** → **repair** `nearest` → **fit** (increments obs_count for `nearest_x`) → **predict** → **batch age** (`age ← f^(T_end−age_at)·age + Σ_t f^(T_end−t)` over chunk timestamps, same increment for all observers). `StreamBatchMode::Incremental` uses batch size 1; `Parallel { chunk_size }` snapshots query with rayon, then processes sample/repair/fit/predict/age on the mutated model.

**`sdostream-clust`** (streaming clustering): `SdoStreamClustModel` wraps `SdoStreamModel` with a `CutoffCache`. Each observer keeps a distance-sorted nearest list of **live** observers (active and idle). Local cutoff = distance to the `χ`-th active neighbor (`chi` as proportion in `(0,1]` → `max(3, ⌊chi·k⌋)`, or absolute integer `≥ 3`); global is the lagged median of locals; edges use `ζ · local + (1 − ζ) · global`. Lists are repaired after observer/active-set changes, then filled to `χ` (+ optional extra actives) and the ball `global · (1 + ε)` (`nearest_radius_safeguard`, default `0.2`). DFS components of size ≥ `e` (default `3`) become semantic labels. Complementarity IPW sampling is on by default; weighted observe is off. See [ARCHITECTURE.md](ARCHITECTURE.md).

| Crate | Modules |
|-------|---------|
| `sdo` | `config`, `error`, `model`, `observer`, `score`, `search`, `train`, `tree_index` |
| `sdostream` | `batch`, `config`, `error`, `init`, `learn`, `model`, `observer`, `pipeline`, `rank_cache`, `sampler`, `search`, `stream` |
| `sdostream-clust` | `batch`, `config`, `cutoff`, `error`, `label`, `learn`, `model`, `pipeline`, `stream` |

## Requirements

- Rust (stable) and Cargo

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
| `k` | Number of observers (fixed after construction; sampling replaces worst) |
| `x` | Nearest observers for scoring and observation updates |
| `t` | Memory length `T`; fading `f = exp(-1/T)` |
| `n_features` | Input dimension (required at construction) |
| `t0` | Initial observer time (default `0.0`) |
| `initial_points` / `InitialModelSpec` | Given points, or random unit hypercube |
| `initial_counts` | Given counts, or uniform random in `[0, 1)` |
| `target_sampling_rate` | Target samples per time unit; sampling window = current batch times |
| `rho` | Fraction of idle observers |

## Parameters (batch `sdo`)

| Parameter | Meaning |
|-----------|---------|
| `k` | Number of observer points (random sample from training data) |
| `x` | Number of nearest observers used when counting observations and for scoring (typically 3–10) |
| `n_features` | Input dimension (required at construction; `fit`/`score_samples` validate against data width) |
| `rho` | Fraction of **idle** observers: `k_idle = ⌊ρ·k⌋`, `n_active = k - k_idle` (paper suggests ρ ≈ 0.3) |
| `seed` | Seed for reproducible observer selection |

After training, observers are sorted by observation count (descending), with tie-break by smaller stable `observer_index`. An observer is **active** if it ranks above the first idle slot (comparison against the threshold observer at position `n_active`).

## Build & test

```bash
cargo test -p sdo
cargo build -p sdo --release
```

## Algorithm (summary)

1. **Training**: Sample `k` observers from `S`; for each point, find `x` nearest observers and increment observation counts `P(j)`.
2. **Idle marking**: `k_idle = ⌊ρ·k⌋`; sort observers by `P(j)` (desc), tie-break by index; first `n_active = k - k_idle` are active.
3. **Application**: For each point, filtered k-NN until `m = ⌈x/2⌉` **active** observers; score = the `m`-th active distance.

## Dependencies

- **[mtree](https://github.com/5imonk/mtree)** — M-Tree index (Euclidean L2, SIMD on x86_64), used by `sdo` (and transitively by `sdostream`)
- `sdostream` depends on `sdo` via path (`crates/sdostream/Cargo.toml`)
- `rayon`, `rand`, `rand_chacha`, `thiserror`

**License note:** `mtree` is LGPL-3.0. This project is LGPL-3.0 as well; respect license terms when distributing binaries.

## Tests

```bash
cargo test -p sdo                    # Unit- + Integrationstests
cargo test -p sdo --test integration # nur crates/sdo/tests/integration.rs
cargo test -p sdostream
cargo test -p sdostream --test integration
cargo test -p sdostream-clust
```

Details: [crates/sdo/tests/README.md](crates/sdo/tests/README.md), [crates/sdostream/tests/README.md](crates/sdostream/tests/README.md).

## Benchmarks

```bash
cargo bench -p sdo
cargo bench -p sdostream
```

Details: [crates/sdo/benches/README.md](crates/sdo/benches/README.md), [crates/sdostream/benches/README.md](crates/sdostream/benches/README.md). HTML-Reports unter `target/criterion/`.

## References

- F. Iglesias Vázquez, T. Zseby, A. Zimek, *Outlier Detection Based on Low Density Models*, IEEE ICDM Workshops, 2018.
- A. Hartl, F. Iglesias, T. Zseby, *SDOstream: Low-Density Models for Streaming Outlier Detection*, ESANN 2020.
- [CN-TU/dSalmon](https://github.com/CN-TU/dSalmon) reference C++ implementation.
