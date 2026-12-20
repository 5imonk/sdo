//! Shared Gungraun/Callgrind setup for the reduced instruction-count suite.
//!
//! Included from the `callgrind_*` benches via `#[path]`. Not a bench target.

#![allow(dead_code)]

use std::sync::Once;

use gungraun::{Callgrind, EntryPoint, LibraryBenchmarkConfig};
use sdo_benches::{
    synth_data, BASE_CHI, BASE_CHUNK, BASE_DIM, BASE_X, BASE_ZETA, N, RHO, SECONDARY_SEED, T,
};
use sdostream::{SdoStreamConfig, StreamBatchMode};
use sdostream_clust::SdoStreamClustConfig;

/// Pin Rayon to one thread so Instruction counts stay comparable across machines.
pub fn init_rayon() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build_global()
            .expect("rayon global pool");
    });
}

/// Collect Rayon worker threads and keep `RAYON_NUM_THREADS=1` after Gungraun clears env.
///
/// Default `--toggle-collect` on the bench function leaves spawned workers at Ir=0.
/// `--collect-atstart=yes` plus `EntryPoint::None` counts those workers. Process and
/// setup cost on the main thread is included; at `n=10_000` that is small versus `learn`.
pub fn bench_config() -> LibraryBenchmarkConfig {
    let mut callgrind = Callgrind::with_args(["--collect-atstart=yes"]);
    callgrind.entry_point(EntryPoint::None);
    let mut config = LibraryBenchmarkConfig::default();
    config.env("RAYON_NUM_THREADS", "1");
    config.tool(callgrind);
    config
}

pub fn stream_config(k: usize, x: usize, dim: usize, rate: f64) -> SdoStreamConfig {
    SdoStreamConfig::new(k, x, RHO, SECONDARY_SEED, T, dim)
        .with_target_sampling_rate(rate)
        .with_batch_mode(StreamBatchMode::Parallel {
            chunk_size: BASE_CHUNK,
        })
}

pub fn clust_config(k: usize, x: usize, dim: usize, rate: f64, chi: f64) -> SdoStreamClustConfig {
    let mut config = SdoStreamClustConfig::new(k, x, RHO, SECONDARY_SEED, T, dim, chi, BASE_ZETA);
    config.stream = config
        .stream
        .with_target_sampling_rate(rate)
        .with_batch_mode(StreamBatchMode::Parallel {
            chunk_size: BASE_CHUNK,
        });
    config
}

pub fn setup_stream_k_rate(k: usize, rate: f64) -> (Vec<f64>, SdoStreamConfig) {
    init_rayon();
    (
        synth_data(N, BASE_DIM, SECONDARY_SEED),
        stream_config(k, BASE_X, BASE_DIM, rate),
    )
}

pub fn setup_stream_dim(dim: usize) -> (Vec<f64>, SdoStreamConfig) {
    init_rayon();
    (
        synth_data(N, dim, SECONDARY_SEED),
        stream_config(sdo_benches::BASE_K, BASE_X, dim, sdo_benches::BASE_RATE),
    )
}

pub fn setup_stream_x(x: usize) -> (Vec<f64>, SdoStreamConfig) {
    init_rayon();
    (
        synth_data(N, BASE_DIM, SECONDARY_SEED),
        stream_config(sdo_benches::BASE_K, x, BASE_DIM, sdo_benches::BASE_RATE),
    )
}

pub fn setup_clust_k_rate(k: usize, rate: f64) -> (Vec<f64>, SdoStreamClustConfig) {
    init_rayon();
    (
        synth_data(N, BASE_DIM, SECONDARY_SEED),
        clust_config(k, BASE_X, BASE_DIM, rate, BASE_CHI),
    )
}

pub fn setup_clust_chi(k: usize, chi: f64) -> (Vec<f64>, SdoStreamClustConfig) {
    init_rayon();
    (
        synth_data(N, BASE_DIM, SECONDARY_SEED),
        clust_config(k, BASE_X, BASE_DIM, sdo_benches::BASE_RATE, chi),
    )
}

pub fn setup_clust_dim(dim: usize) -> (Vec<f64>, SdoStreamClustConfig) {
    init_rayon();
    (
        synth_data(N, dim, SECONDARY_SEED),
        clust_config(
            sdo_benches::BASE_K,
            BASE_X,
            dim,
            sdo_benches::BASE_RATE,
            BASE_CHI,
        ),
    )
}

pub fn setup_clust_x(x: usize) -> (Vec<f64>, SdoStreamClustConfig) {
    init_rayon();
    (
        synth_data(N, BASE_DIM, SECONDARY_SEED),
        clust_config(
            sdo_benches::BASE_K,
            x,
            BASE_DIM,
            sdo_benches::BASE_RATE,
            BASE_CHI,
        ),
    )
}
