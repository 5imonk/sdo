use criterion::{black_box, criterion_group, criterion_main, Criterion};
use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdo::{fit, score_samples, SdoConfig};

fn bench_fit(c: &mut Criterion) {
    let mut group = c.benchmark_group("fit");
    for &(k, dim) in &[(50usize, 8usize), (50, 32), (200, 32)] {
        let label = format!("k={k}_dim={dim}");
        group.bench_function(label, |b| {
            let n = 10_000usize;
            let mut rng = ChaCha8Rng::seed_from_u64(0);
            let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();
            let config = SdoConfig::new(k, 5, 0.3, dim, 42);
            b.iter(|| {
                black_box(fit(&data, n, dim, &config).unwrap());
            });
        });
    }
    group.finish();
}

fn bench_score(c: &mut Criterion) {
    let mut group = c.benchmark_group("score");
    for &(k, dim) in &[(50usize, 8usize), (50, 32), (200, 32)] {
        let label = format!("k={k}_dim={dim}");
        let n = 10_000usize;
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();
        let config = SdoConfig::new(k, 5, 0.3, dim, 42);
        let mut model = fit(&data, n, dim, &config).unwrap();
        group.bench_function(label, |b| {
            b.iter(|| {
                black_box(score_samples(&mut model, &data, n, dim).unwrap());
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_fit, bench_score);
criterion_main!(benches);
