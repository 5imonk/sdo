//! Gungraun/Callgrind benches for `sdostream` (`learn` parallel, 1 Rayon thread).
//!
//! Reduced matrix: seed 42, default chunk 256. Seeds `{43,44}` and the chunk sweep
//! stay on Criterion (`benches/stream.rs`).

use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use sdostream::SdoStream;

#[path = "callgrind_common.rs"]
mod callgrind_common;

use callgrind_common::{bench_config, setup_stream_dim, setup_stream_k_rate, setup_stream_x};

#[library_benchmark]
#[bench::k50_rate0_05_seed42(args = (50, 0.05), setup = setup_stream_k_rate)]
#[bench::k50_rate0_2_seed42(args = (50, 0.2), setup = setup_stream_k_rate)]
#[bench::k50_rate0_5_seed42(args = (50, 0.5), setup = setup_stream_k_rate)]
#[bench::k200_rate0_05_seed42(args = (200, 0.05), setup = setup_stream_k_rate)]
#[bench::k200_rate0_2_seed42(args = (200, 0.2), setup = setup_stream_k_rate)]
#[bench::k200_rate0_5_seed42(args = (200, 0.5), setup = setup_stream_k_rate)]
#[bench::k500_rate0_05_seed42(args = (500, 0.05), setup = setup_stream_k_rate)]
#[bench::k500_rate0_2_seed42(args = (500, 0.2), setup = setup_stream_k_rate)]
#[bench::k500_rate0_5_seed42(args = (500, 0.5), setup = setup_stream_k_rate)]
fn learn_k_rate((data, config): (Vec<f64>, sdostream::SdoStreamConfig)) {
    let n = data.len() / config.n_features();
    let mut stream = SdoStream::new(config).unwrap();
    black_box(stream.learn(&data, n, None).unwrap());
}

#[library_benchmark]
#[bench::k200_rate0_2_dim3_seed42(args = (3,), setup = setup_stream_dim)]
#[bench::k200_rate0_2_dim32_seed42(args = (32,), setup = setup_stream_dim)]
fn learn_dim((data, config): (Vec<f64>, sdostream::SdoStreamConfig)) {
    let n = data.len() / config.n_features();
    let mut stream = SdoStream::new(config).unwrap();
    black_box(stream.learn(&data, n, None).unwrap());
}

#[library_benchmark]
#[bench::k200_rate0_2_x3_seed42(args = (3,), setup = setup_stream_x)]
#[bench::k200_rate0_2_x5_seed42(args = (5,), setup = setup_stream_x)]
#[bench::k200_rate0_2_x10_seed42(args = (10,), setup = setup_stream_x)]
fn learn_x((data, config): (Vec<f64>, sdostream::SdoStreamConfig)) {
    let n = data.len() / config.n_features();
    let mut stream = SdoStream::new(config).unwrap();
    black_box(stream.learn(&data, n, None).unwrap());
}

library_benchmark_group!(name = sdostream_k_rate, benchmarks = learn_k_rate);
library_benchmark_group!(name = sdostream_dim, benchmarks = learn_dim);
library_benchmark_group!(name = sdostream_x, benchmarks = learn_x);

main!(
    config = bench_config(),
    library_benchmark_groups = [sdostream_k_rate, sdostream_dim, sdostream_x]
);
