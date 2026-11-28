//! Criterion benches for `sdostream` (`learn` parallel).
//!
//! `learn` includes mtree 2.1 All-Live kNN-graph maintenance (`k_max = x`).
//! Replace / affected-set cost is isolated in `benches/rknn.rs`.
//!
//! Groups: A k×rate×seed, B chunk scaling, D dim, E x.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use sdo_benches::{
    case_id, fmt_rate, synth_data, BASE_CHUNK, BASE_DIM, BASE_K, BASE_RATE, BASE_X, CHUNK_SIZES,
    DIMS_CHECK, KS, N, PRIMARY_SEEDS, RATES, RHO, SECONDARY_SEED, T, XS,
};
use sdostream::{SdoStream, SdoStreamConfig, StreamBatchMode};
use std::time::Duration;

fn stream_config(
    k: usize,
    x: usize,
    dim: usize,
    seed: u64,
    rate: f64,
    chunk_size: usize,
) -> SdoStreamConfig {
    SdoStreamConfig::new(k, x, RHO, seed, T, dim)
        .with_target_sampling_rate(rate)
        .with_batch_mode(StreamBatchMode::Parallel { chunk_size })
}

fn bench_group_defaults(group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>) {
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    group.sample_size(10);
    group.throughput(Throughput::Elements(N as u64));
}

/// A — primary: k × target_sampling_rate × seed
fn bench_k_rate(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_k_rate");
    bench_group_defaults(&mut group);

    for &k in &KS {
        for &rate in &RATES {
            for &seed in &PRIMARY_SEEDS {
                let id = case_id(&[
                    ("k", k.to_string()),
                    ("rate", fmt_rate(rate)),
                    ("seed", seed.to_string()),
                ]);
                let data = synth_data(N, BASE_DIM, seed);
                let config = stream_config(k, BASE_X, BASE_DIM, seed, rate, BASE_CHUNK);
                group.bench_with_input(BenchmarkId::from_parameter(id), &data, |b, data| {
                    b.iter(|| {
                        let mut stream = SdoStream::new(config.clone()).unwrap();
                        black_box(stream.learn(data, N, None).unwrap());
                    });
                });
            }
        }
    }
    group.finish();
}

/// B — chunk_size scaling at fixed k/rate
fn bench_chunk(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_chunk");
    bench_group_defaults(&mut group);

    let data = synth_data(N, BASE_DIM, SECONDARY_SEED);
    for &chunk_size in &CHUNK_SIZES {
        let id = case_id(&[
            ("k", BASE_K.to_string()),
            ("rate", fmt_rate(BASE_RATE)),
            ("chunk", chunk_size.to_string()),
            ("seed", SECONDARY_SEED.to_string()),
        ]);
        let config = stream_config(BASE_K, BASE_X, BASE_DIM, SECONDARY_SEED, BASE_RATE, chunk_size);
        group.bench_with_input(BenchmarkId::from_parameter(id), &chunk_size, |b, &_| {
            b.iter(|| {
                let mut stream = SdoStream::new(config.clone()).unwrap();
                black_box(stream.learn(&data, N, None).unwrap());
            });
        });
    }
    group.finish();
}

/// D — dimension check
fn bench_dim(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_dim");
    bench_group_defaults(&mut group);

    for &dim in &DIMS_CHECK {
        let id = case_id(&[
            ("k", BASE_K.to_string()),
            ("rate", fmt_rate(BASE_RATE)),
            ("dim", dim.to_string()),
            ("seed", SECONDARY_SEED.to_string()),
        ]);
        let data = synth_data(N, dim, SECONDARY_SEED);
        let config = stream_config(BASE_K, BASE_X, dim, SECONDARY_SEED, BASE_RATE, BASE_CHUNK);
        group.bench_with_input(BenchmarkId::from_parameter(id), &dim, |b, &_| {
            b.iter(|| {
                let mut stream = SdoStream::new(config.clone()).unwrap();
                black_box(stream.learn(&data, N, None).unwrap());
            });
        });
    }
    group.finish();
}

/// E — neighbor rank x
fn bench_x(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_x");
    bench_group_defaults(&mut group);

    let data = synth_data(N, BASE_DIM, SECONDARY_SEED);
    for &x in &XS {
        let id = case_id(&[
            ("k", BASE_K.to_string()),
            ("rate", fmt_rate(BASE_RATE)),
            ("x", x.to_string()),
            ("seed", SECONDARY_SEED.to_string()),
        ]);
        let config = stream_config(BASE_K, x, BASE_DIM, SECONDARY_SEED, BASE_RATE, BASE_CHUNK);
        group.bench_with_input(BenchmarkId::from_parameter(id), &x, |b, &_| {
            b.iter(|| {
                let mut stream = SdoStream::new(config.clone()).unwrap();
                black_box(stream.learn(&data, N, None).unwrap());
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_k_rate, bench_chunk, bench_dim, bench_x);
criterion_main!(benches);
