//! Criterion benches for `sdostream-clust` (`learn` parallel).
//!
//! `learn` includes the All-Live kNN graph and Active-RkNN (`k_active = effective_chi`).
//! Replace / affected-set cost is isolated in `benches/rknn.rs`.
//!
//! Groups: A k×rate×seed, B chunk scaling, C relative chi, D dim, E x.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use sdo_benches::{
    case_id, fmt_chi, fmt_rate, synth_data, BASE_CHI, BASE_CHUNK, BASE_DIM, BASE_K, BASE_RATE,
    BASE_X, BASE_ZETA, CHIS, CHUNK_SIZES, DIMS_CHECK, KS, N, PRIMARY_SEEDS, RATES, RHO,
    SECONDARY_SEED, T, XS,
};
use sdostream::StreamBatchMode;
use sdostream_clust::{SdoStreamClust, SdoStreamClustConfig};
use std::time::Duration;

fn clust_config(
    k: usize,
    x: usize,
    dim: usize,
    seed: u64,
    rate: f64,
    chunk_size: usize,
    chi: f64,
) -> SdoStreamClustConfig {
    let mut config = SdoStreamClustConfig::new(k, x, RHO, seed, T, dim, chi, BASE_ZETA);
    config.stream = config
        .stream
        .with_target_sampling_rate(rate)
        .with_batch_mode(StreamBatchMode::Parallel { chunk_size });
    config
}

fn bench_group_defaults(group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>) {
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    group.sample_size(10);
    group.throughput(Throughput::Elements(N as u64));
}

/// A — primary: k × target_sampling_rate × seed
fn bench_k_rate(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_clust_k_rate");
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
                let config =
                    clust_config(k, BASE_X, BASE_DIM, seed, rate, BASE_CHUNK, BASE_CHI);
                group.bench_with_input(BenchmarkId::from_parameter(id), &data, |b, data| {
                    b.iter(|| {
                        let mut stream = SdoStreamClust::new(config.clone()).unwrap();
                        black_box(stream.learn(data, N, None).unwrap());
                    });
                });
            }
        }
    }
    group.finish();
}

/// B — chunk_size scaling
fn bench_chunk(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_clust_chunk");
    bench_group_defaults(&mut group);

    let data = synth_data(N, BASE_DIM, SECONDARY_SEED);
    for &chunk_size in &CHUNK_SIZES {
        let id = case_id(&[
            ("k", BASE_K.to_string()),
            ("rate", fmt_rate(BASE_RATE)),
            ("chunk", chunk_size.to_string()),
            ("seed", SECONDARY_SEED.to_string()),
        ]);
        let config = clust_config(
            BASE_K,
            BASE_X,
            BASE_DIM,
            SECONDARY_SEED,
            BASE_RATE,
            chunk_size,
            BASE_CHI,
        );
        group.bench_with_input(BenchmarkId::from_parameter(id), &chunk_size, |b, &_| {
            b.iter(|| {
                let mut stream = SdoStreamClust::new(config.clone()).unwrap();
                black_box(stream.learn(&data, N, None).unwrap());
            });
        });
    }
    group.finish();
}

/// C — relative chi
fn bench_chi(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_clust_chi");
    bench_group_defaults(&mut group);

    let data = synth_data(N, BASE_DIM, SECONDARY_SEED);
    for &k in &KS {
        for &chi in &CHIS {
            let id = case_id(&[
                ("k", k.to_string()),
                ("rate", fmt_rate(BASE_RATE)),
                ("chi", fmt_chi(chi)),
                ("seed", SECONDARY_SEED.to_string()),
            ]);
            let config =
                clust_config(k, BASE_X, BASE_DIM, SECONDARY_SEED, BASE_RATE, BASE_CHUNK, chi);
            group.bench_with_input(BenchmarkId::from_parameter(id), &(k, chi), |b, &_| {
                b.iter(|| {
                    let mut stream = SdoStreamClust::new(config.clone()).unwrap();
                    black_box(stream.learn(&data, N, None).unwrap());
                });
            });
        }
    }
    group.finish();
}

/// D — dimension check
fn bench_dim(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_clust_dim");
    bench_group_defaults(&mut group);

    for &dim in &DIMS_CHECK {
        let id = case_id(&[
            ("k", BASE_K.to_string()),
            ("rate", fmt_rate(BASE_RATE)),
            ("dim", dim.to_string()),
            ("seed", SECONDARY_SEED.to_string()),
        ]);
        let data = synth_data(N, dim, SECONDARY_SEED);
        let config = clust_config(
            BASE_K,
            BASE_X,
            dim,
            SECONDARY_SEED,
            BASE_RATE,
            BASE_CHUNK,
            BASE_CHI,
        );
        group.bench_with_input(BenchmarkId::from_parameter(id), &dim, |b, &_| {
            b.iter(|| {
                let mut stream = SdoStreamClust::new(config.clone()).unwrap();
                black_box(stream.learn(&data, N, None).unwrap());
            });
        });
    }
    group.finish();
}

/// E — neighbor rank x
fn bench_x(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdostream_clust_x");
    bench_group_defaults(&mut group);

    let data = synth_data(N, BASE_DIM, SECONDARY_SEED);
    for &x in &XS {
        let id = case_id(&[
            ("k", BASE_K.to_string()),
            ("rate", fmt_rate(BASE_RATE)),
            ("x", x.to_string()),
            ("seed", SECONDARY_SEED.to_string()),
        ]);
        let config = clust_config(
            BASE_K,
            x,
            BASE_DIM,
            SECONDARY_SEED,
            BASE_RATE,
            BASE_CHUNK,
            BASE_CHI,
        );
        group.bench_with_input(BenchmarkId::from_parameter(id), &x, |b, &_| {
            b.iter(|| {
                let mut stream = SdoStreamClust::new(config.clone()).unwrap();
                black_box(stream.learn(&data, N, None).unwrap());
            });
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_k_rate,
    bench_chunk,
    bench_chi,
    bench_dim,
    bench_x
);
criterion_main!(benches);
