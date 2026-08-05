use criterion::{
    black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput,
};
use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdostream::{SdoStream, SdoStreamConfig, StreamBatchMode};
use std::time::Duration;

fn bench_learn_mode(c: &mut Criterion, mode: &str, batch_mode: StreamBatchMode) {
    let mut group = c.benchmark_group(mode);
    for &(k, dim) in &[(50usize, 32usize), (200, 32)] {
        let label = format!("k={k}_dim={dim}");
        group.bench_function(label, |b| {
            let config = SdoStreamConfig::new(k, 5, 0.1, 42, 10_000.0, dim)
                .with_batch_mode(batch_mode);
            let n = 10_000usize;
            let mut rng = ChaCha8Rng::seed_from_u64(0);
            let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();
            b.iter(|| {
                let mut stream = SdoStream::new(config.clone()).unwrap();
                black_box(stream.learn(&data, n, None).unwrap());
            });
        });
    }
    group.finish();
}

fn bench_fit_predict(c: &mut Criterion) {
    let mut group = c.benchmark_group("fit_predict_row");
    let dim = 32;
    let config = SdoStreamConfig::new(50, 5, 0.1, 42, 10_000.0, dim);
    let n = 10_000usize;
    let mut rng = ChaCha8Rng::seed_from_u64(0);
    let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();
    group.bench_function("k50_dim32", |b| {
        b.iter(|| {
            let mut stream = SdoStream::new(config.clone()).unwrap();
            for i in 0..n {
                let start = i * dim;
                let row = &data[start..start + dim];
                black_box(stream.fit_predict(row, i as f64).unwrap());
            }
        });
    });
    group.finish();
}

/// Sweep `chunk_size` to measure parallel-learn scaling (throughput = points/s).
fn bench_chunk_size_sweep(c: &mut Criterion) {
    let k = 50usize;
    let dim = 32usize;
    let n = 10_000usize;
    let mut rng = ChaCha8Rng::seed_from_u64(0);
    let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();

    let mut group = c.benchmark_group("learn_chunk_size");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    group.sample_size(10);
    group.throughput(Throughput::Elements(n as u64));

    for &chunk_size in &[1usize, 8, 32, 128, 512, 2048, 8192] {
        group.bench_with_input(
            BenchmarkId::new("k50_dim32", chunk_size),
            &chunk_size,
            |b, &chunk_size| {
                let config = SdoStreamConfig::new(k, 5, 0.1, 42, 10_000.0, dim)
                    .with_batch_mode(StreamBatchMode::Parallel { chunk_size });
                b.iter(|| {
                    let mut stream = SdoStream::new(config.clone()).unwrap();
                    black_box(stream.learn(&data, n, None).unwrap());
                });
            },
        );
    }
    group.finish();
}

fn benches(c: &mut Criterion) {
    bench_chunk_size_sweep(c);
    bench_fit_predict(c);
    bench_learn_mode(c, "learn_incremental", StreamBatchMode::Incremental);
    bench_learn_mode(
        c,
        "learn_parallel",
        StreamBatchMode::Parallel { chunk_size: 512 },
    );
}

criterion_group!(criterion_benches, benches);
criterion_main!(criterion_benches);
