//! Gungraun/Callgrind benches for batch `sdo` (`fit` / `score`, 1 Rayon thread).
//!
//! Same `k × dim` grid as Criterion `benches/batch.rs`, seed 42.

use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use sdo::{fit, score_samples, SdoConfig, SdoModel};
use sdo_benches::{synth_data, BASE_X, N, RHO, SECONDARY_SEED};

#[path = "callgrind_common.rs"]
mod callgrind_common;

use callgrind_common::{bench_config, init_rayon};

fn setup_fit(k: usize, dim: usize) -> (Vec<f64>, usize, SdoConfig) {
    init_rayon();
    (
        synth_data(N, dim, SECONDARY_SEED),
        dim,
        SdoConfig::new(k, BASE_X, RHO, dim, SECONDARY_SEED),
    )
}

fn setup_score(k: usize, dim: usize) -> (SdoModel, Vec<f64>, usize) {
    init_rayon();
    let data = synth_data(N, dim, SECONDARY_SEED);
    let config = SdoConfig::new(k, BASE_X, RHO, dim, SECONDARY_SEED);
    let model = fit(&data, N, dim, &config).unwrap();
    (model, data, dim)
}

#[library_benchmark]
#[bench::k50_dim3_seed42(args = (50, 3), setup = setup_fit)]
#[bench::k50_dim32_seed42(args = (50, 32), setup = setup_fit)]
#[bench::k200_dim3_seed42(args = (200, 3), setup = setup_fit)]
#[bench::k200_dim32_seed42(args = (200, 32), setup = setup_fit)]
#[bench::k500_dim3_seed42(args = (500, 3), setup = setup_fit)]
#[bench::k500_dim32_seed42(args = (500, 32), setup = setup_fit)]
fn bench_fit((data, dim, config): (Vec<f64>, usize, SdoConfig)) {
    black_box(fit(&data, N, dim, &config).unwrap());
}

#[library_benchmark]
#[bench::k50_dim3_seed42(args = (50, 3), setup = setup_score)]
#[bench::k50_dim32_seed42(args = (50, 32), setup = setup_score)]
#[bench::k200_dim3_seed42(args = (200, 3), setup = setup_score)]
#[bench::k200_dim32_seed42(args = (200, 32), setup = setup_score)]
#[bench::k500_dim3_seed42(args = (500, 3), setup = setup_score)]
#[bench::k500_dim32_seed42(args = (500, 32), setup = setup_score)]
fn bench_score((mut model, data, dim): (SdoModel, Vec<f64>, usize)) {
    black_box(score_samples(&mut model, &data, N, dim).unwrap());
}

library_benchmark_group!(name = sdo_fit, benchmarks = bench_fit);
library_benchmark_group!(name = sdo_score, benchmarks = bench_score);

main!(
    config = bench_config(),
    library_benchmark_groups = [sdo_fit, sdo_score]
);
