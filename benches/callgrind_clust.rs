//! Gungraun/Callgrind benches for `sdostream-clust` (`learn` parallel, 1 Rayon thread).
//!
//! Reduced matrix: seed 42, default chunk 256. Seeds `{43,44}` and the chunk sweep
//! stay on Criterion (`benches/clust.rs`).

use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use sdostream_clust::SdoStreamClust;

#[path = "callgrind_common.rs"]
mod callgrind_common;

use callgrind_common::{
    bench_config, setup_clust_chi, setup_clust_dim, setup_clust_k_rate, setup_clust_x,
};

#[library_benchmark]
#[bench::k50_rate0_05_seed42(args = (50, 0.05), setup = setup_clust_k_rate)]
#[bench::k50_rate0_2_seed42(args = (50, 0.2), setup = setup_clust_k_rate)]
#[bench::k50_rate0_5_seed42(args = (50, 0.5), setup = setup_clust_k_rate)]
#[bench::k200_rate0_05_seed42(args = (200, 0.05), setup = setup_clust_k_rate)]
#[bench::k200_rate0_2_seed42(args = (200, 0.2), setup = setup_clust_k_rate)]
#[bench::k200_rate0_5_seed42(args = (200, 0.5), setup = setup_clust_k_rate)]
#[bench::k500_rate0_05_seed42(args = (500, 0.05), setup = setup_clust_k_rate)]
#[bench::k500_rate0_2_seed42(args = (500, 0.2), setup = setup_clust_k_rate)]
#[bench::k500_rate0_5_seed42(args = (500, 0.5), setup = setup_clust_k_rate)]
fn learn_k_rate((data, config): (Vec<f64>, sdostream_clust::SdoStreamClustConfig)) {
    let n = data.len() / config.stream.n_features();
    let mut stream = SdoStreamClust::new(config).unwrap();
    black_box(stream.learn(&data, n, None).unwrap());
}

#[library_benchmark]
#[bench::k50_rate0_2_chi0_05_seed42(args = (50, 0.05), setup = setup_clust_chi)]
#[bench::k50_rate0_2_chi0_15_seed42(args = (50, 0.15), setup = setup_clust_chi)]
#[bench::k50_rate0_2_chi0_3_seed42(args = (50, 0.3), setup = setup_clust_chi)]
#[bench::k200_rate0_2_chi0_05_seed42(args = (200, 0.05), setup = setup_clust_chi)]
#[bench::k200_rate0_2_chi0_15_seed42(args = (200, 0.15), setup = setup_clust_chi)]
#[bench::k200_rate0_2_chi0_3_seed42(args = (200, 0.3), setup = setup_clust_chi)]
#[bench::k500_rate0_2_chi0_05_seed42(args = (500, 0.05), setup = setup_clust_chi)]
#[bench::k500_rate0_2_chi0_15_seed42(args = (500, 0.15), setup = setup_clust_chi)]
#[bench::k500_rate0_2_chi0_3_seed42(args = (500, 0.3), setup = setup_clust_chi)]
fn learn_chi((data, config): (Vec<f64>, sdostream_clust::SdoStreamClustConfig)) {
    let n = data.len() / config.stream.n_features();
    let mut stream = SdoStreamClust::new(config).unwrap();
    black_box(stream.learn(&data, n, None).unwrap());
}

#[library_benchmark]
#[bench::k200_rate0_2_dim3_seed42(args = (3,), setup = setup_clust_dim)]
#[bench::k200_rate0_2_dim32_seed42(args = (32,), setup = setup_clust_dim)]
fn learn_dim((data, config): (Vec<f64>, sdostream_clust::SdoStreamClustConfig)) {
    let n = data.len() / config.stream.n_features();
    let mut stream = SdoStreamClust::new(config).unwrap();
    black_box(stream.learn(&data, n, None).unwrap());
}

#[library_benchmark]
#[bench::k200_rate0_2_x3_seed42(args = (3,), setup = setup_clust_x)]
#[bench::k200_rate0_2_x5_seed42(args = (5,), setup = setup_clust_x)]
#[bench::k200_rate0_2_x10_seed42(args = (10,), setup = setup_clust_x)]
fn learn_x((data, config): (Vec<f64>, sdostream_clust::SdoStreamClustConfig)) {
    let n = data.len() / config.stream.n_features();
    let mut stream = SdoStreamClust::new(config).unwrap();
    black_box(stream.learn(&data, n, None).unwrap());
}

library_benchmark_group!(name = sdostream_clust_k_rate, benchmarks = learn_k_rate);
library_benchmark_group!(name = sdostream_clust_chi, benchmarks = learn_chi);
library_benchmark_group!(name = sdostream_clust_dim, benchmarks = learn_dim);
library_benchmark_group!(name = sdostream_clust_x, benchmarks = learn_x);

main!(
    config = bench_config(),
    library_benchmark_groups = [
        sdostream_clust_k_rate,
        sdostream_clust_chi,
        sdostream_clust_dim,
        sdostream_clust_x
    ]
);
