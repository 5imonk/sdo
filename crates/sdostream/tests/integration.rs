use sdostream::{SdoStream, SdoStreamConfig};

fn config(k: usize, dim: usize) -> SdoStreamConfig {
    SdoStreamConfig {
        k,
        x: 3,
        t: 1_000.0,
        rho_idle: 0.1,
        n_features: dim,
    }
}

#[test]
fn first_point_zero_score_and_sampled() {
    let mut s = SdoStream::new(config(5, 2), 0).unwrap();
    let score = s.fit_predict(&[0.1, 0.2], 0.0).unwrap();
    assert_eq!(score, 0.0);
    assert!(s.last_was_sampled());
    assert_eq!(s.observer_count(), 1);
}

#[test]
fn observer_count_bounded_by_k() {
    let mut s = SdoStream::new(config(5, 2), 1).unwrap();
    for i in 0..100 {
        let x = i as f64 * 0.01;
        s.fit_predict(&[x, x + 1.0], i as f64).unwrap();
    }
    assert!(s.observer_count() <= 5);
}

#[test]
fn learn_batch_finite_scores() {
    let mut s = SdoStream::new(config(8, 3), 2).unwrap();
    let data: Vec<f64> = (0..30 * 3).map(|i| (i as f64) * 0.01).collect();
    let scores = s.learn(&data, 30, None).unwrap();
    assert_eq!(scores.len(), 30);
    assert!(scores.iter().all(|s| s.is_finite()));
}

#[test]
fn score_without_update() {
    let mut s = SdoStream::new(config(6, 2), 3).unwrap();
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
    let mut s = SdoStream::new(config(4, 2), 4).unwrap();
    s.fit_predict(&[0.0, 0.0], 0.0).unwrap();
    s.fit_predict(&[1.0, 1.0], 1.0).unwrap();
    assert_eq!(s.data_points_processed(), 2);
}
