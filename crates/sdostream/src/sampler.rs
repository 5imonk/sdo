//! Batch sampling: draw `l ~ Binomial(n, p)`, then keep the `l` points with lowest keys.
//!
//! - Unweighted: `p = (target_rate * batch_time) / n`, keys `s_i ~ U(0,1)`.
//! - Weighted: `p = (target_rate * batch_time) / sum(w)`, keys `s_i * w_i`.
//!
//! `batch_time` is the gap between the last timestamp of this batch and the last timestamp
//! of the previously processed batch.
//!
//! Unweighted sampling is distributionally identical to independent Bernoulli(`p`) draws;
//! the Binomial + lowest-keys form matches the weighted path.

use rand::Rng;

/// Time spanned by the batch relative to the previous batch end.
pub fn batch_time(last_batch_end_time: f64, batch_end_time: f64) -> f64 {
    let dt = batch_end_time - last_batch_end_time;
    if dt.is_finite() && dt > 0.0 {
        dt
    } else {
        0.0
    }
}

/// Inclusion probability for `Binomial(n, p)`.
///
/// Without weights: `p = (target_rate * batch_time) / n`.
/// With weights: `p = (target_rate * batch_time) / sum(w)`.
pub fn sample_probability(
    target_rate: f64,
    batch_time: f64,
    n: usize,
    weights: Option<&[f64]>,
) -> f64 {
    if n == 0 || !target_rate.is_finite() || target_rate <= 0.0 || batch_time <= 0.0 {
        return 0.0;
    }
    let denom = match weights {
        Some(w) => {
            debug_assert_eq!(w.len(), n);
            let sum: f64 = w.iter().copied().sum();
            if !sum.is_finite() || sum <= 0.0 {
                return 0.0;
            }
            sum
        }
        None => n as f64,
    };
    ((target_rate * batch_time) / denom).clamp(0.0, 1.0)
}

fn binomial(n: usize, p: f64, rng: &mut impl Rng) -> usize {
    if n == 0 || p <= 0.0 {
        return 0;
    }
    if p >= 1.0 {
        return n;
    }
    (0..n).filter(|_| rng.gen::<f64>() < p).count()
}

/// Returns a length-`n` mask: `true` where the point is sampled into the observer set.
///
/// Draws `l ~ Binomial(n, p)`, then selects the `l` indices with lowest keys
/// (`s_i` unweighted, or `s_i * w_i` when weights are given).
pub fn sample_mask(
    n: usize,
    target_rate: f64,
    batch_time: f64,
    weights: Option<&[f64]>,
    rng: &mut impl Rng,
) -> Vec<bool> {
    let mut mask = vec![false; n];
    if n == 0 {
        return mask;
    }
    if let Some(w) = weights {
        assert_eq!(w.len(), n, "weights length must match batch size");
    }

    let p = sample_probability(target_rate, batch_time, n, weights);
    let l = binomial(n, p, rng);
    if l == 0 {
        return mask;
    }
    if l >= n {
        mask.fill(true);
        return mask;
    }

    let mut keys: Vec<(f64, usize)> = (0..n)
        .map(|i| {
            let s = rng.gen::<f64>();
            let key = match weights {
                Some(w) => s * w[i],
                None => s,
            };
            (key, i)
        })
        .collect();

    // `keys[0..l]` become the `l` lowest keys.
    keys.select_nth_unstable_by(l, |a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.cmp(&b.1))
    });
    for &(_, i) in &keys[..l] {
        mask[i] = true;
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn probability_unweighted_matches_target_mass() {
        // rate=2, batch_time=5, n=10 → expected samples = 10, p = 1
        let p = sample_probability(2.0, 5.0, 10, None);
        assert!((p - 1.0).abs() < 1e-12);
    }

    #[test]
    fn probability_scales_with_batch_time() {
        // rate=2, dt=1, n=10 → E[l]=2, p=0.2
        let p = sample_probability(2.0, 1.0, 10, None);
        assert!((p - 0.2).abs() < 1e-12);
    }

    #[test]
    fn probability_weighted_uses_sum_w() {
        let w = [1.0, 1.0, 2.0, 2.0]; // sum=6
                                      // rate=3, dt=2 → mass=6, p=1
        let p = sample_probability(3.0, 2.0, 4, Some(&w));
        assert!((p - 1.0).abs() < 1e-12);
    }

    #[test]
    fn unit_weights_match_unweighted_probability() {
        let w = [1.0; 8];
        let p_w = sample_probability(2.0, 1.0, 8, Some(&w));
        let p = sample_probability(2.0, 1.0, 8, None);
        assert!((p_w - p).abs() < 1e-12);
    }

    #[test]
    fn sample_mask_exact_count() {
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        // Force p=1 → always n samples
        let mask = sample_mask(7, 100.0, 1.0, None, &mut rng);
        assert_eq!(mask.iter().filter(|&&b| b).count(), 7);
    }

    #[test]
    fn sample_mask_zero_when_no_time() {
        let mut rng = ChaCha8Rng::seed_from_u64(1);
        let mask = sample_mask(5, 2.0, 0.0, None, &mut rng);
        assert!(mask.iter().all(|&b| !b));
    }

    #[test]
    fn higher_weight_less_likely_among_lowest_keys() {
        // Deterministic: fix keys via seeded RNG and large weight gap.
        let mut hits = [0usize; 2];
        for seed in 0..500u64 {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            // p large enough that l is often 1
            let mask = sample_mask(2, 0.5, 1.0, Some(&[0.01, 100.0]), &mut rng);
            if mask[0] {
                hits[0] += 1;
            }
            if mask[1] {
                hits[1] += 1;
            }
        }
        assert!(
            hits[0] > hits[1] * 5,
            "low weight should be sampled much more often: {hits:?}"
        );
    }

    #[test]
    fn batch_time_non_positive() {
        assert_eq!(batch_time(1.0, 1.0), 0.0);
        assert_eq!(batch_time(2.0, 1.0), 0.0);
        assert!((batch_time(0.0, 1.5) - 1.5).abs() < 1e-12);
    }
}
