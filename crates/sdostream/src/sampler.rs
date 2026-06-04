/// Sampling probability from batch timestamps (window = current batch).
pub fn sample_probability(target_rate: f64, batch_times: &[f64]) -> f64 {
    if batch_times.len() < 2 {
        return 0.5;
    }
    let mut sum_dt = 0.0;
    for w in batch_times.windows(2) {
        sum_dt += w[1] - w[0];
    }
    let mean_dt = sum_dt / (batch_times.len() - 1) as f64;
    if mean_dt <= 0.0 || !mean_dt.is_finite() {
        return 0.5;
    }
    let actual_rate = 1.0 / mean_dt;
    if !actual_rate.is_finite() || actual_rate <= 0.0 {
        return 0.5;
    }
    (target_rate / actual_rate).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_interval_matches_target() {
        let times: Vec<f64> = (0..10).map(|i| i as f64 * 0.5).collect();
        let p = sample_probability(2.0, &times);
        assert!((p - 1.0).abs() < 1e-9);
    }

    #[test]
    fn single_timestamp_fallback() {
        assert!((sample_probability(2.0, &[1.0]) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn incremental_two_point_window() {
        let p = sample_probability(2.0, &[0.0, 1.0]);
        assert!((p - 1.0).abs() < 1e-9);
    }
}
