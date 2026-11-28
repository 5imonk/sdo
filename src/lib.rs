//! Shared defaults and synthetic data for the standalone bench suite.
//!
//! ## `target_sampling_rate` convention
//!
//! The library field is samples per time unit (`> 0`). With `learn(..., times = None)`
//! timestamps are `0..n`, so per chunk `batch_time ≈ chunk_size` and
//! `p ≈ rate` (clamped to `[0, 1]`). Swept values in `(0, 1]` are therefore
//! interpretable as approximate sample fractions.

use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;

pub const N: usize = 10_000;
pub const RHO: f64 = 0.1;
pub const T: f64 = 10_000.0;
pub const BASE_CHUNK: usize = 256;
pub const BASE_DIM: usize = 32;
pub const BASE_X: usize = 5;
pub const BASE_CHI: f64 = 0.15;
pub const BASE_ZETA: f64 = 0.5;
pub const BASE_RATE: f64 = 0.2;
pub const BASE_K: usize = 200;

/// Primary matrix seeds (data + model config seed).
pub const PRIMARY_SEEDS: [u64; 3] = [42, 43, 44];
pub const SECONDARY_SEED: u64 = 42;

pub const KS: [usize; 3] = [50, 200, 500];
pub const RATES: [f64; 3] = [0.05, 0.2, 0.5];
pub const CHUNK_SIZES: [usize; 7] = [1, 8, 32, 128, 256, 512, 2048];
pub const CHIS: [f64; 3] = [0.05, 0.15, 0.3];
pub const DIMS_CHECK: [usize; 2] = [3, 32];
pub const XS: [usize; 3] = [3, 5, 10];

/// Synthetic `[0,1)` row-major data; `data_seed` only affects the points.
pub fn synth_data(n: usize, dim: usize, data_seed: u64) -> Vec<f64> {
    let mut rng = ChaCha8Rng::seed_from_u64(data_seed);
    (0..n * dim).map(|_| rng.gen::<f64>()).collect()
}

pub fn case_id(parts: &[(&str, String)]) -> String {
    parts
        .iter()
        .map(|(k, v)| format!("{k}{v}"))
        .collect::<Vec<_>>()
        .join("_")
}

pub fn fmt_rate(rate: f64) -> String {
    format!("{rate}")
}

pub fn fmt_chi(chi: f64) -> String {
    format!("{chi}")
}

pub mod rknn;
