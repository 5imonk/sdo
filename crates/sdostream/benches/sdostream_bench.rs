use criterion::{black_box, criterion_group, criterion_main, Criterion};
use rand::Rng;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use sdostream::{SdoStream, SdoStreamConfig};

fn bench_fit_predict(c: &mut Criterion) {
    let mut group = c.benchmark_group("fit_predict");
    for &(k, dim) in &[(50usize, 8usize), (50, 32), (200, 32)] {
        let label = format!("k={k}_dim={dim}");
        group.bench_function(label, |b| {
            let config = SdoStreamConfig {
                k,
                x: 5,
                t: 10_000.0,
                rho_idle: 0.1,
                n_features: dim,
            };
            let n = 10_000usize;
            let mut rng = ChaCha8Rng::seed_from_u64(0);
            let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();
            b.iter(|| {
                let mut stream = SdoStream::new(config.clone(), 42).unwrap();
                for i in 0..n {
                    let start = i * dim;
                    let row = &data[start..start + dim];
                    black_box(stream.fit_predict(row, i as f64).unwrap());
                }
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_fit_predict);
criterion_main!(benches);
