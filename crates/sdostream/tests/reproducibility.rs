// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Same config seed → bit-identical `(score, sampled)` sequences.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdostream::{SdoStream, SdoStreamConfig, StepOutcome, StreamBatchMode};

fn assert_outcomes_eq(a: &[StepOutcome], b: &[StepOutcome]) {
    assert_eq!(a.len(), b.len(), "outcome length mismatch");
    for (i, (oa, ob)) in a.iter().zip(b.iter()).enumerate() {
        assert_eq!(
            oa.sampled, ob.sampled,
            "sampled mismatch at row {i}: {:?} vs {:?}",
            oa.sampled, ob.sampled
        );
        assert_eq!(
            oa.scores.absolute.unwrap().to_bits(),
            ob.scores.absolute.unwrap().to_bits(),
            "score mismatch at row {i}: {:?} vs {:?}",
            oa.scores,
            ob.scores
        );
    }
}

fn run_twice(config: SdoStreamConfig, data: &[f64], n_rows: usize, times: &[f64]) {
    let mut s1 = SdoStream::new(config.clone()).unwrap();
    let mut s2 = SdoStream::new(config.clone()).unwrap();
    let o1 = s1.learn(data, n_rows, Some(times)).unwrap();
    let o2 = s2.learn(data, n_rows, Some(times)).unwrap();
    assert_eq!(o1.len(), n_rows);
    assert_outcomes_eq(&o1, &o2);
    assert_eq!(s1.observer_count(), config.k());
    assert_eq!(s2.observer_count(), config.k());
    assert!(o1.iter().all(|o| o.scores.absolute.unwrap().is_finite()));
}

/// Two slowly drifting clusters plus occasional outliers (data RNG ≠ model seed).
fn synthetic_stream(n: usize, d: usize, data_seed: u64) -> (Vec<f64>, Vec<f64>) {
    let mut rng = ChaCha8Rng::seed_from_u64(data_seed);
    let mut data = Vec::with_capacity(n * d);
    let mut times = Vec::with_capacity(n);
    for i in 0..n {
        let t = (i + 1) as f64;
        times.push(t);
        let drift = (i as f64) * 0.0003;
        let outlier = rng.gen::<f64>() < 0.02;
        if outlier {
            for _ in 0..d {
                data.push(rng.gen::<f64>() * 4.0 - 1.0);
            }
        } else {
            let cluster = if rng.gen::<bool>() { 0.0 } else { 1.0 };
            for j in 0..d {
                let center = cluster + drift * (j as f64 + 1.0);
                data.push(center + rng.gen::<f64>() * 0.15 - 0.075);
            }
        }
    }
    (data, times)
}

#[test]
fn same_seed_incremental_reproducible() {
    let n = 2500;
    let d = 2;
    let (data, times) = synthetic_stream(n, d, 7);
    let config = SdoStreamConfig::new(50, 5, 0.1, 42, 500.0, d);
    run_twice(config, &data, n, &times);
}

#[test]
fn same_seed_parallel_reproducible() {
    let n = 2500;
    let d = 2;
    let (data, times) = synthetic_stream(n, d, 11);
    let config = SdoStreamConfig::new(50, 5, 0.1, 42, 500.0, d)
        .with_batch_mode(StreamBatchMode::Parallel { chunk_size: 128 });
    run_twice(config, &data, n, &times);
}

struct ArffFeatures {
    n_rows: usize,
    n_features: usize,
    features: Vec<f64>,
}

fn load_arff_features(path: &Path) -> Result<ArffFeatures, String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let reader = BufReader::new(file);
    let mut in_data = false;
    let mut n_features: Option<usize> = None;
    let mut features = Vec::new();
    let mut n_rows = 0usize;

    for (line_no, line) in reader.lines().enumerate() {
        let line = line.map_err(|e| format!("{}:{}: {e}", path.display(), line_no + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('%') {
            continue;
        }
        if !in_data {
            if trimmed.eq_ignore_ascii_case("@data") {
                in_data = true;
            }
            continue;
        }
        let mut cols: Vec<f64> = Vec::new();
        for part in trimmed.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let v: f64 = part
                .parse()
                .map_err(|_| format!("{}:{}: not a number: {part}", path.display(), line_no + 1))?;
            cols.push(v);
        }
        if cols.len() < 2 {
            return Err(format!(
                "{}:{}: expected at least one feature and a class",
                path.display(),
                line_no + 1
            ));
        }
        cols.pop(); // class
        let n_cols = cols.len();
        match n_features {
            None => n_features = Some(n_cols),
            Some(n) if n != n_cols => {
                return Err(format!(
                    "{}:{}: expected {n} features, got {n_cols}",
                    path.display(),
                    line_no + 1
                ));
            }
            Some(_) => {}
        }
        features.extend(cols);
        n_rows += 1;
    }

    if !in_data {
        return Err(format!("{}: missing @data section", path.display()));
    }
    if n_rows == 0 {
        return Err(format!("{}: no data rows", path.display()));
    }
    Ok(ArffFeatures {
        n_rows,
        n_features: n_features.unwrap(),
        features,
    })
}

fn scale_features_unit_box(features: &mut [f64], n_rows: usize, d: usize) {
    if d == 0 || n_rows == 0 {
        return;
    }
    let mut min = vec![f64::INFINITY; d];
    let mut max = vec![f64::NEG_INFINITY; d];
    for row in features.chunks_exact(d) {
        for (j, &v) in row.iter().enumerate() {
            min[j] = min[j].min(v);
            max[j] = max[j].max(v);
        }
    }
    for row in features.chunks_exact_mut(d) {
        for (j, v) in row.iter_mut().enumerate() {
            let span = max[j] - min[j];
            *v = if span > 0.0 {
                (*v - min[j]) / span
            } else {
                0.5
            };
        }
    }
}

fn resolve_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SDO_DATA_DIR") {
        return PathBuf::from(dir);
    }
    // crates/sdostream → workspace root → sibling `data/`
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../data")
}

/// Large real stream (~10k). Requires sibling `data/` or `SDO_DATA_DIR`.
///
/// ```bash
/// cargo test -p sdostream --test reproducibility --release -- --ignored
/// ```
#[test]
#[ignore = "needs ../data/example/concept_drift.arff (or SDO_DATA_DIR); slow in debug"]
fn same_seed_concept_drift_arff_reproducible() {
    let path = resolve_data_dir().join("example/concept_drift.arff");
    if !path.is_file() {
        eprintln!(
            "skip: missing {} (set SDO_DATA_DIR or place ARFF under sibling data/)",
            path.display()
        );
        return;
    }
    let mut table = load_arff_features(&path).unwrap_or_else(|e| panic!("{e}"));
    scale_features_unit_box(&mut table.features, table.n_rows, table.n_features);
    let times: Vec<f64> = (1..=table.n_rows).map(|i| i as f64).collect();
    let config = SdoStreamConfig::new(80, 5, 0.1, 99, 200.0, table.n_features);
    run_twice(config, &table.features, table.n_rows, &times);
}
