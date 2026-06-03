use criterion::{black_box, criterion_group, criterion_main, Criterion};
use rand::Rng;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use sdostream::{SdoStream, SdoStreamConfig, StreamBatchMode};

fn bench_learn_mode(c: &mut Criterion, mode: &str, batch_mode: StreamBatchMode) {
    let mut group = c.benchmark_group(mode);
    for &(k, dim) in &[(50usize, 32usize), (200, 32)] {
        let label = format!("k={k}_dim={dim}");
        group.bench_function(label, |b| {
            let mut config = SdoStreamConfig::new(k, 5, 0.1, 42, 10_000.0)
                .with_batch_mode(batch_mode);
            config.n_features = dim;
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
    let mut config = SdoStreamConfig::new(50, 5, 0.1, 42, 10_000.0);
    config.n_features = 32;
    let n = 10_000usize;
    let dim = 32;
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

fn benches(c: &mut Criterion) {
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
