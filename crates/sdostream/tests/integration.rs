// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use sdostream::{
    InitialCounts, InitialModelSpec, InitialPoints, SdoStream, SdoStreamConfig, StreamBatchMode,
};

fn config(k: usize, seed: u64, n_features: usize) -> SdoStreamConfig {
    SdoStreamConfig::new(k, 3, 0.1, seed, 1_000.0, n_features)
}

#[test]
fn starts_with_k_observers() {
    let s = SdoStream::new(config(5, 0, 2)).unwrap();
    assert_eq!(s.observer_count(), 5);
}

#[test]
fn first_point_finite_score() {
    let mut s = SdoStream::new(config(5, 0, 2)).unwrap();
    let out = s.fit_predict(&[0.1, 0.2], 0.0).unwrap();
    assert!(out.scores.absolute.unwrap().is_finite());
    assert_eq!(s.observer_count(), 5);
}

#[test]
fn observer_count_stays_k() {
    let mut s = SdoStream::new(config(5, 1, 2)).unwrap();
    for i in 0..100 {
        let x = i as f64 * 0.01;
        s.fit_predict(&[x, x + 1.0], i as f64).unwrap();
    }
    assert_eq!(s.observer_count(), 5);
}

#[test]
fn learn_batch_finite_scores() {
    let mut s = SdoStream::new(config(8, 2, 3)).unwrap();
    let data: Vec<f64> = (0..30 * 3).map(|i| (i as f64) * 0.01).collect();
    let outcomes = s.learn(&data, 30, None).unwrap();
    assert_eq!(outcomes.len(), 30);
    assert!(outcomes
        .iter()
        .all(|o| o.scores.absolute.unwrap().is_finite()));
}

#[test]
fn learn_parallel_chunk_finite_scores() {
    let cfg = config(8, 2, 3).with_batch_mode(StreamBatchMode::Parallel { chunk_size: 8 });
    let mut s = SdoStream::new(cfg).unwrap();
    let data: Vec<f64> = (0..40 * 3).map(|i| (i as f64) * 0.01).collect();
    let outcomes = s.learn(&data, 40, None).unwrap();
    assert_eq!(outcomes.len(), 40);
    assert!(outcomes
        .iter()
        .all(|o| o.scores.absolute.unwrap().is_finite()));
    assert_eq!(s.observer_count(), 8);
}

#[test]
fn score_without_update() {
    let mut s = SdoStream::new(config(6, 3, 2)).unwrap();
    for i in 0..20 {
        s.fit_predict(&[i as f64 * 0.1, 0.5], i as f64).unwrap();
    }
    let before = s.score(&[1.0, 1.0], 1).unwrap();
    let before2 = s.score(&[1.0, 1.0], 1).unwrap();
    assert_eq!(before, before2);
    assert!(before[0].absolute.unwrap().is_finite());
}

#[test]
fn score_point_without_update() {
    let mut s = SdoStream::new(config(6, 3, 2)).unwrap();
    for i in 0..20 {
        s.fit_predict(&[i as f64 * 0.1, 0.5], i as f64).unwrap();
    }
    let a = s.predict(&[1.0, 1.0]).unwrap();
    let b = s.predict(&[1.0, 1.0]).unwrap();
    assert_eq!(a, b);
    assert!(a.absolute.unwrap().is_finite());
    assert_eq!(a, s.score(&[1.0, 1.0], 1).unwrap()[0]);
}

#[test]
fn data_points_processed_increments() {
    let mut s = SdoStream::new(config(4, 4, 2)).unwrap();
    s.fit_predict(&[0.0, 0.0], 0.0).unwrap();
    s.fit_predict(&[1.0, 1.0], 1.0).unwrap();
    assert_eq!(s.data_points_processed(), 2);
}

#[test]
fn observations_sum_positive_after_learn() {
    let mut s = SdoStream::new(config(5, 3, 2)).unwrap();
    for i in 0..5 {
        s.fit_predict(&[i as f64, i as f64 * 0.1], i as f64)
            .unwrap();
    }
    assert!(s.stream_model().observations_sum(10.0) > 0.0);
}

#[test]
fn init_given_spec_smoke() {
    let points: Vec<f64> = (0..5 * 2).map(|i| (i as f64) * 0.1).collect();
    let spec = InitialModelSpec {
        points: InitialPoints::Given(points),
        t0: 5.0,
        counts: InitialCounts::Given(vec![0.1, 0.2, 0.3, 0.4, 0.5]),
    };
    let s = SdoStream::new(config(5, 7, 2).with_initial(spec)).unwrap();
    assert_eq!(s.observer_count(), 5);
}

#[test]
fn fit_predict_returns_sampled_flag() {
    let mut s = SdoStream::new(config(5, 0, 2)).unwrap();
    let out = s.fit_predict(&[0.1, 0.2], 0.0).unwrap();
    // Flag is part of the return value (not stored on the stream).
    let _ = out.sampled;
}
