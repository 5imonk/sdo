use sdostream::{SdoStream, SdoStreamConfig, StreamBatchMode};

fn config(k: usize, seed: u64) -> SdoStreamConfig {
    SdoStreamConfig::new(k, 3, 0.1, seed, 1_000.0)
}

#[test]
fn first_point_zero_score_and_sampled() {
    let mut s = SdoStream::new(config(5, 0)).unwrap();
    let score = s.fit_predict(&[0.1, 0.2], 0.0).unwrap();
    assert_eq!(score, 0.0);
    assert!(s.last_was_sampled());
    assert_eq!(s.observer_count(), 1);
}

#[test]
fn observer_count_bounded_by_k() {
    let mut s = SdoStream::new(config(5, 1)).unwrap();
    for i in 0..100 {
        let x = i as f64 * 0.01;
        s.fit_predict(&[x, x + 1.0], i as f64).unwrap();
    }
    assert!(s.observer_count() <= 5);
}

#[test]
fn learn_batch_finite_scores() {
    let mut s = SdoStream::new(config(8, 2)).unwrap();
    let data: Vec<f64> = (0..30 * 3).map(|i| (i as f64) * 0.01).collect();
    let scores = s.learn(&data, 30, None).unwrap();
    assert_eq!(scores.len(), 30);
    assert!(scores.iter().all(|s| s.is_finite()));
}

#[test]
fn learn_parallel_chunk_finite_scores() {
    let cfg = config(8, 2).with_batch_mode(StreamBatchMode::Parallel { chunk_size: 8 });
    let mut s = SdoStream::new(cfg).unwrap();
    let data: Vec<f64> = (0..40 * 3).map(|i| (i as f64) * 0.01).collect();
    let scores = s.learn(&data, 40, None).unwrap();
    assert_eq!(scores.len(), 40);
    assert!(scores.iter().all(|s| s.is_finite()));
    assert!(s.observer_count() <= 8);
}

#[test]
fn score_without_update() {
    let mut s = SdoStream::new(config(6, 3)).unwrap();
    for i in 0..20 {
        s.fit_predict(&[i as f64 * 0.1, 0.5], i as f64).unwrap();
    }
    let before = s.score(&[1.0, 1.0]).unwrap();
    let before2 = s.score(&[1.0, 1.0]).unwrap();
    assert_eq!(before, before2);
    assert!(before.is_finite());
}

#[test]
fn data_points_processed_increments() {
    let mut s = SdoStream::new(config(4, 4)).unwrap();
    s.fit_predict(&[0.0, 0.0], 0.0).unwrap();
    s.fit_predict(&[1.0, 1.0], 1.0).unwrap();
    assert_eq!(s.data_points_processed(), 2);
}

#[test]
fn observations_sum_positive_after_learn() {
    let mut s = SdoStream::new(config(5, 3)).unwrap();
    for i in 0..5 {
        s.fit_predict(&[i as f64, i as f64 * 0.1], i as f64).unwrap();
    }
    assert!(s.stream_model().observations_sum(10.0) > 0.0);
}
