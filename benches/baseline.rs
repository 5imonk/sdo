//! Basis-Messung für PR 4 — Performance-Referenz für sdostream und sdostream-clust.
//! Parameter: k∈{50,200,500}, rate∈{0.05,0.15,0.4}, chi(clust)∈{0.05,0.15,0.4},
//! x=5, dim=32, n=5000, IPW on, zeta=0.5.

use criterion::{black_box, criterion_group, criterion_main, Criterion, Throughput};
use sdostream::{SdoStream, SdoStreamConfig, StreamBatchMode};
use sdostream_clust::{SdoStreamClust, SdoStreamClustConfig};

const N: usize = 5000;
const DIM: usize = 32;
const X: usize = 5;
const ZETA: f64 = 0.5;

fn stream_learn(c: &mut Criterion) {
    let mut group = c.benchmark_group("stream_learn");
    group.warm_up_time(std::time::Duration::from_secs(1));
    group.measurement_time(std::time::Duration::from_secs(3));
    group.sample_size(10);
    group.throughput(Throughput::Elements(N as u64));

    for &k in &[50, 200, 500] {
        for &rate in &[0.05, 0.15, 0.4] {
            let id = format!("k{}_rate{}", k, rate);
            let data: Vec<f64> = (0..N * DIM).map(|i| (i as f64) * 0.001 % 1.0).collect();
            let config = SdoStreamConfig::new(k, X, 0.1, 42, 10_000.0, DIM)
                .with_target_sampling_rate(rate)
                .with_batch_mode(StreamBatchMode::Parallel { chunk_size: 256 });
            group.bench_with_input(
                criterion::BenchmarkId::from_parameter(id),
                &data,
                |b, data| {
                    b.iter(|| {
                        let mut stream = SdoStream::new(config.clone()).unwrap();
                        black_box(stream.learn(data, N, None).unwrap());
                    });
                },
            );
        }
    }
    group.finish();
}

fn clust_learn(c: &mut Criterion) {
    let mut group = c.benchmark_group("clust_learn");
    group.warm_up_time(std::time::Duration::from_secs(1));
    group.measurement_time(std::time::Duration::from_secs(3));
    group.sample_size(10);
    group.throughput(Throughput::Elements(N as u64));

    for &k in &[50, 200, 500] {
        for &chi in &[0.05, 0.15, 0.4] {
            for &rate in &[0.05, 0.15, 0.4] {
                let id = format!("k{}_chi{}_rate{}", k, chi, rate);
                let data: Vec<f64> = (0..N * DIM).map(|i| (i as f64) * 0.001 % 1.0).collect();
                let mut config =
                    SdoStreamClustConfig::new(k, X, 0.1, 42, 10_000.0, DIM, chi, ZETA);
                config.stream = config.stream.with_target_sampling_rate(rate);
                config.stream =
                    config.stream.with_batch_mode(StreamBatchMode::Parallel { chunk_size: 256 });
                group.bench_with_input(
                    criterion::BenchmarkId::from_parameter(id),
                    &data,
                    |b, data| {
                        b.iter(|| {
                            let mut clust = SdoStreamClust::new(config.clone()).unwrap();
                            black_box(clust.learn(data, N, None).unwrap());
                        });
                    },
                );
            }
        }
    }
    group.finish();
}

criterion_group!(benches, stream_learn, clust_learn);
criterion_main!(benches);
