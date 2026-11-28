//! Criterion benches for batch `sdo` (fit / score).
//!
//! `fit` builds the All-Live kNN graph (`k_max = x`) with the observer model.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use sdo::{fit, score_samples, SdoConfig};
use sdo_benches::{
    case_id, synth_data, BASE_X, DIMS_CHECK, KS, N, RHO, SECONDARY_SEED,
};
use std::time::Duration;

fn bench_group_defaults(group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>) {
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(3));
    group.sample_size(10);
    group.throughput(Throughput::Elements(N as u64));
}

fn bench_fit(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdo_fit");
    bench_group_defaults(&mut group);

    for &k in &KS {
        for &dim in &DIMS_CHECK {
            let id = case_id(&[
                ("k", k.to_string()),
                ("dim", dim.to_string()),
                ("seed", SECONDARY_SEED.to_string()),
            ]);
            let data = synth_data(N, dim, SECONDARY_SEED);
            let config = SdoConfig::new(k, BASE_X, RHO, dim, SECONDARY_SEED);
            group.bench_with_input(BenchmarkId::from_parameter(id), &(k, dim), |b, &_| {
                b.iter(|| {
                    black_box(fit(&data, N, dim, &config).unwrap());
                });
            });
        }
    }
    group.finish();
}

fn bench_score(c: &mut Criterion) {
    let mut group = c.benchmark_group("sdo_score");
    bench_group_defaults(&mut group);

    for &k in &KS {
        for &dim in &DIMS_CHECK {
            let id = case_id(&[
                ("k", k.to_string()),
                ("dim", dim.to_string()),
                ("seed", SECONDARY_SEED.to_string()),
            ]);
            let data = synth_data(N, dim, SECONDARY_SEED);
            let config = SdoConfig::new(k, BASE_X, RHO, dim, SECONDARY_SEED);
            let mut model = fit(&data, N, dim, &config).unwrap();
            group.bench_with_input(BenchmarkId::from_parameter(id), &(k, dim), |b, &_| {
                b.iter(|| {
                    black_box(score_samples(&mut model, &data, N, dim).unwrap());
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench_fit, bench_score);
criterion_main!(benches);
