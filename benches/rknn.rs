//! Criterion benches for one RkNN-backed replace and cutoff refresh.
//!
//! Model size is `k` (no `n=10_000` learn). `learn` / `fit` in the other benches already
//! include All-Live graph maintenance; this group isolates replace vs graph refresh vs
//! forward kNN. Clustering uses relative `chi = 0.15` (Active-RkNN).

use criterion::{black_box, criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion};
use sdo_benches::rknn::{prepare_cold, prepare_warm, RknnKind, RKNN_KS, RKNN_XS};
use std::time::Duration;

fn bench_group_defaults(group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>) {
    group.warm_up_time(Duration::from_millis(500));
    group.measurement_time(Duration::from_secs(2));
    group.sample_size(10);
}

fn case_id(kind: RknnKind, k: usize, x: usize) -> String {
    format!("{}_k{k}_x{x}", kind.as_str())
}

fn bench_replace(c: &mut Criterion) {
    let mut group = c.benchmark_group("rknn_replace");
    bench_group_defaults(&mut group);
    for kind in RknnKind::all() {
        for &k in &RKNN_KS {
            for &x in &RKNN_XS {
                let id = case_id(kind, k, x);
                group.bench_function(BenchmarkId::from_parameter(&id), |b| {
                    b.iter_batched(
                        || prepare_warm(kind, k, x),
                        |mut model| black_box(model.replace_once()),
                        BatchSize::LargeInput,
                    );
                });
            }
        }
    }
    group.finish();
}

fn bench_refresh_graph(c: &mut Criterion) {
    let mut group = c.benchmark_group("rknn_refresh_graph");
    bench_group_defaults(&mut group);
    for kind in RknnKind::all() {
        for &k in &RKNN_KS {
            for &x in &RKNN_XS {
                let id = case_id(kind, k, x);
                group.bench_function(BenchmarkId::from_parameter(&id), |b| {
                    b.iter_batched(
                        || prepare_cold(kind, k, x),
                        |mut model| model.refresh_graph(),
                        BatchSize::LargeInput,
                    );
                });
            }
        }
    }
    group.finish();
}

fn bench_refresh_knn(c: &mut Criterion) {
    let mut group = c.benchmark_group("rknn_refresh_knn");
    bench_group_defaults(&mut group);
    for kind in RknnKind::all() {
        for &k in &RKNN_KS {
            for &x in &RKNN_XS {
                let id = case_id(kind, k, x);
                group.bench_function(BenchmarkId::from_parameter(&id), |b| {
                    b.iter_batched(
                        || prepare_cold(kind, k, x),
                        |model| model.refresh_knn(),
                        BatchSize::LargeInput,
                    );
                });
            }
        }
    }
    group.finish();
}

criterion_group!(benches, bench_replace, bench_refresh_graph, bench_refresh_knn);
criterion_main!(benches);
