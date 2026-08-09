use criterion::{black_box, BenchmarkId, Criterion, Throughput};
use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdostream::{ActiveTreeStrategy, SdoStream, SdoStreamConfig, StreamBatchMode};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn bench_learn_mode(c: &mut Criterion, mode: &str, batch_mode: StreamBatchMode) {
    let mut group = c.benchmark_group(mode);
    for &(k, dim) in &[(50usize, 32usize), (200, 32)] {
        let label = format!("k={k}_dim={dim}");
        group.bench_function(label, |b| {
            let config =
                SdoStreamConfig::new(k, 5, 0.1, 42, 10_000.0, dim).with_batch_mode(batch_mode);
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

/// Cross `ActiveTreeStrategy` × `k` × `dim` × `chunk_size` for parallel-learn throughput.
fn bench_chunk_tree_sweep(c: &mut Criterion) {
    let n = 10_000usize;
    let dims = [8usize, 128];
    let ks = [50usize, 200, 500];
    let strategies = [
        ("live", ActiveTreeStrategy::Live),
        ("active", ActiveTreeStrategy::Active),
        ("active_full_rebuild", ActiveTreeStrategy::ActiveFullRebuild),
    ];
    let chunk_sizes = [1usize, 8, 32, 128, 512, 2048, 8192];

    let mut group = c.benchmark_group("learn_chunk_tree");
    group.warm_up_time(Duration::from_secs(1));
    group.measurement_time(Duration::from_secs(5));
    group.sample_size(10);
    group.throughput(Throughput::Elements(n as u64));

    for &dim in &dims {
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let data: Vec<f64> = (0..n * dim).map(|_| rng.gen::<f64>()).collect();

        for &k in &ks {
            for &(label, tree_kind) in &strategies {
                for &chunk_size in &chunk_sizes {
                    let id = format!("{label}_k{k}_d{dim}");
                    group.bench_with_input(
                        BenchmarkId::new(id, chunk_size),
                        &chunk_size,
                        |b, &chunk_size| {
                            let config = SdoStreamConfig::new(k, 5, 0.1, 42, 10_000.0, dim)
                                .with_batch_mode(StreamBatchMode::Parallel { chunk_size })
                                .with_tree_kind(tree_kind);
                            b.iter(|| {
                                let mut stream = SdoStream::new(config.clone()).unwrap();
                                black_box(stream.learn(&data, n, None).unwrap());
                            });
                        },
                    );
                }
            }
        }
    }
    group.finish();
}

fn benches(c: &mut Criterion) {
    bench_chunk_size_sweep(c);
    bench_chunk_tree_sweep(c);
    bench_fit_predict(c);
    bench_learn_mode(c, "learn_incremental", StreamBatchMode::Incremental);
    bench_learn_mode(
        c,
        "learn_parallel",
        StreamBatchMode::Parallel { chunk_size: 512 },
    );
}

fn criterion_dir() -> PathBuf {
    let local = PathBuf::from("target/criterion");
    if local.is_dir() {
        return local;
    }
    std::env::var_os("CARGO_TARGET_DIR")
        .map(|p| PathBuf::from(p).join("criterion"))
        .unwrap_or(local)
}

/// Harvest Criterion `new/estimates.json` for `learn_chunk_tree` into a TSV under `benches/`.
fn write_learn_chunk_tree_results() -> std::io::Result<()> {
    let group_dir = criterion_dir().join("learn_chunk_tree");
    if !group_dir.is_dir() {
        eprintln!(
            "skip learn_chunk_tree TSV: {} not found (group not run?)",
            group_dir.display()
        );
        return Ok(());
    }

    let mut rows: Vec<(String, String, f64, f64, f64)> = Vec::new();
    collect_estimate_rows(&group_dir, &mut rows)?;
    // Current matrix IDs: `{strategy}_k{k}_d{dim}` (drop legacy `live` / `active` dirs).
    rows.retain(|(id, _, _, _, _)| id.contains("_k") && id.contains("_d"));
    rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));

    let mut out = String::from(
        "# learn_chunk_tree Criterion summary (mean point estimate)\n\
         # generated after cargo bench; do not commit\n\
         function_id\tchunk_size\tmean_ns\tmean_s\tthrpt_elem_per_s\n",
    );
    for (function_id, chunk, mean_ns, mean_s, thrpt) in &rows {
        out.push_str(&format!(
            "{function_id}\t{chunk}\t{mean_ns:.0}\t{mean_s:.6}\t{thrpt:.3}\n"
        ));
    }

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("benches/learn_chunk_tree_results.tsv");
    fs::write(&path, out)?;
    println!("wrote {} ({} rows)", path.display(), rows.len());
    Ok(())
}

fn collect_estimate_rows(
    dir: &Path,
    rows: &mut Vec<(String, String, f64, f64, f64)>,
) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        if name == "report" || name == "base" || name == "new" {
            continue;
        }

        let estimates = path.join("new").join("estimates.json");
        let benchmark = path.join("new").join("benchmark.json");
        if estimates.is_file() && benchmark.is_file() {
            if let Some(row) = parse_result_row(&estimates, &benchmark) {
                rows.push(row);
            }
            continue;
        }

        // Nested: function_id/chunk_size/new/...
        collect_estimate_rows(&path, rows)?;
    }
    Ok(())
}

fn parse_result_row(
    estimates_path: &Path,
    benchmark_path: &Path,
) -> Option<(String, String, f64, f64, f64)> {
    let estimates: serde_json::Value = serde_json::from_str(&fs::read_to_string(estimates_path).ok()?).ok()?;
    let benchmark: serde_json::Value = serde_json::from_str(&fs::read_to_string(benchmark_path).ok()?).ok()?;

    let mean_ns = estimates
        .pointer("/mean/point_estimate")?
        .as_f64()?;
    let function_id = benchmark.get("function_id")?.as_str()?.to_string();
    let chunk = benchmark
        .get("value_str")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let elems = benchmark
        .pointer("/throughput/Elements")
        .and_then(|v| v.as_u64())
        .unwrap_or(10_000) as f64;

    let mean_s = mean_ns * 1e-9;
    let thrpt = if mean_s > 0.0 { elems / mean_s } else { 0.0 };
    Some((function_id, chunk, mean_ns, mean_s, thrpt))
}

fn main() {
    let mut c = Criterion::default().configure_from_args();
    benches(&mut c);
    c.final_summary();
    if let Err(e) = write_learn_chunk_tree_results() {
        eprintln!("warning: could not write learn_chunk_tree results TSV: {e}");
    }
}
