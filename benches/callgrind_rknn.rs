//! Gungraun/Callgrind benches for one RkNN replace and cutoff refresh.
//!
//! Same grid as Criterion `benches/rknn.rs`. Model setup stays in Gungraun `setup`.

use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use sdo_benches::rknn::{prepare_cold, prepare_warm, PreparedRknn, RknnKind};

#[path = "callgrind_common.rs"]
mod callgrind_common;

use callgrind_common::{bench_config, init_rayon};

fn setup_warm(kind: RknnKind, k: usize, x: usize) -> PreparedRknn {
    init_rayon();
    prepare_warm(kind, k, x)
}

fn setup_cold(kind: RknnKind, k: usize, x: usize) -> PreparedRknn {
    init_rayon();
    prepare_cold(kind, k, x)
}

#[library_benchmark]
#[bench::stream_k50_x5(args = (RknnKind::Stream, 50, 5), setup = setup_warm)]
#[bench::stream_k50_x10(args = (RknnKind::Stream, 50, 10), setup = setup_warm)]
#[bench::stream_k200_x5(args = (RknnKind::Stream, 200, 5), setup = setup_warm)]
#[bench::stream_k200_x10(args = (RknnKind::Stream, 200, 10), setup = setup_warm)]
#[bench::stream_k500_x5(args = (RknnKind::Stream, 500, 5), setup = setup_warm)]
#[bench::stream_k500_x10(args = (RknnKind::Stream, 500, 10), setup = setup_warm)]
#[bench::clust_k50_x5(args = (RknnKind::Clust, 50, 5), setup = setup_warm)]
#[bench::clust_k50_x10(args = (RknnKind::Clust, 50, 10), setup = setup_warm)]
#[bench::clust_k200_x5(args = (RknnKind::Clust, 200, 5), setup = setup_warm)]
#[bench::clust_k200_x10(args = (RknnKind::Clust, 200, 10), setup = setup_warm)]
#[bench::clust_k500_x5(args = (RknnKind::Clust, 500, 5), setup = setup_warm)]
#[bench::clust_k500_x10(args = (RknnKind::Clust, 500, 10), setup = setup_warm)]
fn replace(mut model: PreparedRknn) {
    black_box(model.replace_once());
}

#[library_benchmark]
#[bench::stream_k50_x5(args = (RknnKind::Stream, 50, 5), setup = setup_cold)]
#[bench::stream_k50_x10(args = (RknnKind::Stream, 50, 10), setup = setup_cold)]
#[bench::stream_k200_x5(args = (RknnKind::Stream, 200, 5), setup = setup_cold)]
#[bench::stream_k200_x10(args = (RknnKind::Stream, 200, 10), setup = setup_cold)]
#[bench::stream_k500_x5(args = (RknnKind::Stream, 500, 5), setup = setup_cold)]
#[bench::stream_k500_x10(args = (RknnKind::Stream, 500, 10), setup = setup_cold)]
#[bench::clust_k50_x5(args = (RknnKind::Clust, 50, 5), setup = setup_cold)]
#[bench::clust_k50_x10(args = (RknnKind::Clust, 50, 10), setup = setup_cold)]
#[bench::clust_k200_x5(args = (RknnKind::Clust, 200, 5), setup = setup_cold)]
#[bench::clust_k200_x10(args = (RknnKind::Clust, 200, 10), setup = setup_cold)]
#[bench::clust_k500_x5(args = (RknnKind::Clust, 500, 5), setup = setup_cold)]
#[bench::clust_k500_x10(args = (RknnKind::Clust, 500, 10), setup = setup_cold)]
fn refresh_graph(mut model: PreparedRknn) {
    model.refresh_graph();
}

#[library_benchmark]
#[bench::stream_k50_x5(args = (RknnKind::Stream, 50, 5), setup = setup_cold)]
#[bench::stream_k50_x10(args = (RknnKind::Stream, 50, 10), setup = setup_cold)]
#[bench::stream_k200_x5(args = (RknnKind::Stream, 200, 5), setup = setup_cold)]
#[bench::stream_k200_x10(args = (RknnKind::Stream, 200, 10), setup = setup_cold)]
#[bench::stream_k500_x5(args = (RknnKind::Stream, 500, 5), setup = setup_cold)]
#[bench::stream_k500_x10(args = (RknnKind::Stream, 500, 10), setup = setup_cold)]
#[bench::clust_k50_x5(args = (RknnKind::Clust, 50, 5), setup = setup_cold)]
#[bench::clust_k50_x10(args = (RknnKind::Clust, 50, 10), setup = setup_cold)]
#[bench::clust_k200_x5(args = (RknnKind::Clust, 200, 5), setup = setup_cold)]
#[bench::clust_k200_x10(args = (RknnKind::Clust, 200, 10), setup = setup_cold)]
#[bench::clust_k500_x5(args = (RknnKind::Clust, 500, 5), setup = setup_cold)]
#[bench::clust_k500_x10(args = (RknnKind::Clust, 500, 10), setup = setup_cold)]
fn refresh_knn(model: PreparedRknn) {
    model.refresh_knn();
}

library_benchmark_group!(name = rknn_replace, benchmarks = replace);
library_benchmark_group!(name = rknn_refresh_graph, benchmarks = refresh_graph);
library_benchmark_group!(name = rknn_refresh_knn, benchmarks = refresh_knn);

main!(
    config = bench_config(),
    library_benchmark_groups = [rknn_replace, rknn_refresh_graph, rknn_refresh_knn]
);
