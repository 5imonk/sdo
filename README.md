# SDO performance suite

Orphan branch `benches/standalone` with **only** Criterion benches and phase-profile tooling. The library lives in the main `sdo` tree (GitHub or a local sibling checkout).

Expected layout:

```
rust/
  sdo/          # library (main)
  sdo-benches/  # this worktree
  mtree/        # optional local patch
```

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
# All benches (slow)
cargo bench

# One group / filter
cargo bench --bench stream -- sdostream_k_rate
cargo bench --bench clust -- sdostream_clust_chunk
cargo bench --bench batch -- sdo_fit

# HTML
# → target/criterion/report/index.html

# Phase profile (Instant sections; needs library `profile` feature)
cargo run --release --features profile --bin phase_profile
# → out/phase_profile.tsv , out/phase_profile.md

./scripts/run_matrix.sh
./scripts/run_phase_profile.sh
```

Flamegraph / `perf`: see [`FLAMEGRAPH.md`](FLAMEGRAPH.md).

## Relation to `main`

Library instrumentation (`features.profile`, `sdo::profile`) stays on `main` (zero-cost when off). This branch owns measurement harnesses and docs only.
