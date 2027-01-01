// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdo::{fit, observer_ge, score_samples, SdoConfig, SdoError};

fn toy_data_small() -> (Vec<f64>, usize, usize) {
    let data = vec![
        0.0, 0.0, //
        0.1, 0.0, //
        0.0, 0.1, //
        0.1, 0.1, //
        0.05, 0.05, //
        10.0, 10.0, //
    ];
    (data, 6, 2)
}

fn cluster_with_outlier(n_cluster: usize, dim: usize) -> (Vec<f64>, usize, usize) {
    let mut rng = ChaCha8Rng::seed_from_u64(0);
    let mut data = Vec::with_capacity((n_cluster + 1) * dim);
    for _ in 0..n_cluster {
        for _ in 0..dim {
            data.push(rng.gen::<f64>());
        }
    }
    data.extend(std::iter::repeat(50.0).take(dim));
    (data, n_cluster + 1, dim)
}

fn median(values: &[f64]) -> f64 {
    let mut v: Vec<f64> = values.to_vec();
    v.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

fn config(k: usize, x: usize, rho: f64, n_features: usize, seed: u64) -> SdoConfig {
    SdoConfig::new(k, x, rho, n_features, seed)
}

#[test]
fn fit_then_score_samples_len_and_finite() {
    let (data, rows, cols) = toy_data_small();
    let mut model = fit(&data, rows, cols, &config(4, 2, 0.25, cols, 42)).unwrap();
    let scores = score_samples(&mut model, &data, rows, cols).unwrap();
    assert_eq!(scores.len(), rows);
    assert!(scores.iter().all(|s| s.is_finite()));
}

#[test]
fn outlier_scores_higher() {
    let (data, rows, cols) = cluster_with_outlier(20, 4);
    let mut model = fit(&data, rows, cols, &config(10, 3, 0.3, cols, 7)).unwrap();
    let scores = score_samples(&mut model, &data, rows, cols).unwrap();
    let rest_median = median(&scores[..rows - 1]);
    assert!(scores[rows - 1] > rest_median);
}

#[test]
fn same_seed_reproducible() {
    let (data, rows, cols) = cluster_with_outlier(15, 3);
    let cfg = config(8, 3, 0.25, cols, 99);
    let mut m1 = fit(&data, rows, cols, &cfg).unwrap();
    let mut m2 = fit(&data, rows, cols, &cfg).unwrap();
    let s1 = score_samples(&mut m1, &data, rows, cols).unwrap();
    let s2 = score_samples(&mut m2, &data, rows, cols).unwrap();
    assert_eq!(s1, s2);
}

#[test]
fn score_samples_idempotent() {
    let (data, rows, cols) = toy_data_small();
    let mut model = fit(&data, rows, cols, &config(5, 2, 0.1, cols, 1)).unwrap();
    let a = score_samples(&mut model, &data, rows, cols).unwrap();
    let b = score_samples(&mut model, &data, rows, cols).unwrap();
    assert_eq!(a, b);
}

#[test]
fn observers_sorted_after_fit() {
    let (data, rows, cols) = toy_data_small();
    let model = fit(&data, rows, cols, &config(5, 2, 0.1, cols, 1)).unwrap();
    let ids = model.observers_sorted();
    assert_eq!(ids.len(), model.k);
    for i in 0..ids.len().saturating_sub(1) {
        let a = ids[i];
        let b = ids[i + 1];
        assert!(observer_ge(
            model.count(a).unwrap(),
            a,
            model.count(b).unwrap(),
            b
        ));
    }
}

#[test]
fn higher_rho_fewer_active() {
    let (data, rows, cols) = toy_data_small();
    let m_low = fit(&data, rows, cols, &config(5, 2, 0.1, cols, 7)).unwrap();
    let m_high = fit(&data, rows, cols, &config(5, 2, 0.5, cols, 7)).unwrap();
    assert!(m_high.n_active_observers() <= m_low.n_active_observers());
}

#[test]
fn fit_rejects_k_gt_n_rows() {
    let (data, rows, cols) = toy_data_small();
    let err = fit(&data, rows, cols, &config(100, 2, 0.1, cols, 0))
        .err()
        .expect("fit should fail");
    assert!(matches!(err, SdoError::InvalidK { k: 100, m: 6 }));
}

#[test]
fn fit_rejects_feature_mismatch() {
    let (data, rows, cols) = toy_data_small();
    let err = fit(&data, rows, cols, &config(4, 2, 0.1, cols + 1, 0))
        .err()
        .expect("fit should fail");
    assert!(matches!(
        err,
        SdoError::FeatureMismatch {
            expected: 3,
            got: 2
        }
    ));
}
