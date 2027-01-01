// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Batch sampling budget and ranking keys for the stream pipeline.
//!
//! The pipeline draws `l ~ Binomial(n, p)` and ranks rows by keys `s_i` (unweighted) or
//! `s_i / w_i` (IPW). With complementarity IPW, [`crate::pipeline::sample`] runs a **sequential**
//! loop and [`crate::config::SampleRepair`] decides whether `w(p)` is refreshed (`Full`,
//! `Candidate`, or `Frozen`). `Full` also redraws `l` (usually `l' = l`).
//!
//! - Unweighted: `p = (target_rate * batch_time) / n`, keys `s_i ~ U(0,1)`.
//! - Weighted (IPW): `p = (target_rate * batch_time * mean(w)) / n`, keys `s_i / w_i`
//!   (higher weight → lower key → preferred).
//!
//! `batch_time` is the gap between the last timestamp of this batch and the last timestamp
//! of the previously processed batch.
//!
//! [`sample_mask`] remains a one-shot helper (tests / simple draws). Unit weights match
//! unweighted probability.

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
/// With weights: `p = (target_rate * batch_time * mean(w)) / n`
/// (so `E[l] ≈ rate · Δt · mean(w)`; incremental `n=1` → `P = clamp(rate · Δt · w, 0, 1)`).
pub fn sample_probability(
    target_rate: f64,
    batch_time: f64,
    n: usize,
    weights: Option<&[f64]>,
) -> f64 {
    if n == 0 || !target_rate.is_finite() || target_rate <= 0.0 || batch_time <= 0.0 {
        return 0.0;
    }
    let mean_w = match weights {
        Some(w) => {
            debug_assert_eq!(w.len(), n);
            let sum: f64 = w.iter().copied().sum();
            if !sum.is_finite() || sum <= 0.0 {
                return 0.0;
            }
            sum / n as f64
        }
        None => 1.0,
    };
    ((target_rate * batch_time * mean_w) / n as f64).clamp(0.0, 1.0)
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

/// Draw sample budget `l ~ Binomial(n, p)` with `p` from [`sample_probability`].
pub fn sample_count(
    n: usize,
    target_rate: f64,
    batch_time: f64,
    weights: Option<&[f64]>,
    rng: &mut impl Rng,
) -> usize {
    if n == 0 {
        return 0;
    }
    if let Some(w) = weights {
        assert_eq!(w.len(), n, "weights length must match batch size");
    }
    let p = sample_probability(target_rate, batch_time, n, weights);
    binomial(n, p, rng)
}

/// Independent keys `s_i ~ U(0,1)` for lowest-key / IPW ranking.
pub fn sample_keys(n: usize, rng: &mut impl Rng) -> Vec<f64> {
    (0..n).map(|_| rng.gen::<f64>()).collect()
}

/// Ranking key for index `i`: `s_i` unweighted, or `s_i / w_i` when weighted.
pub fn sample_rank_key(s: f64, weight: Option<f64>) -> f64 {
    match weight {
        Some(wi) if wi > 0.0 && wi.is_finite() => s / wi,
        Some(_) => f64::INFINITY,
        None => s,
    }
}

/// Returns a length-`n` mask: `true` where the point is sampled into the observer set.
///
/// Draws `l ~ Binomial(n, p)`, then selects the `l` indices with lowest keys
/// (`s_i` unweighted, or `s_i / w_i` when weights are given — higher `w` preferred).
///
/// The stream pipeline does not call this. It ranks inside the sequential replace loop.
/// Kept for tests and one-shot draws; non-test builds therefore see no callers.
#[cfg_attr(not(test), allow(dead_code))]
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

    let l = sample_count(n, target_rate, batch_time, weights, rng);
    if l == 0 {
        return mask;
    }
    if l >= n {
        mask.fill(true);
        return mask;
    }

    let keys_s = sample_keys(n, rng);
    let mut keys: Vec<(f64, usize)> = (0..n)
        .map(|i| {
            let key = sample_rank_key(keys_s[i], weights.map(|w| w[i]));
            (key, i)
        })
        .collect();

    // `keys[0..l]` become the `l` lowest keys.
    keys.select_nth_unstable_by(l, |a, b| sdo::cmp_f64(a.0, b.0).then_with(|| a.1.cmp(&b.1)));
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
    fn probability_weighted_scales_with_mean_w() {
        let w = [1.0, 1.0, 2.0, 2.0]; // mean=1.5
                                      // rate=2, dt=1, n=4 → E[l]=2*1*1.5=3, p=3/4=0.75
        let p = sample_probability(2.0, 1.0, 4, Some(&w));
        assert!((p - 0.75).abs() < 1e-12);
    }

    #[test]
    fn probability_weighted_mean_gt_one_can_saturate() {
        let w = [2.0, 2.0, 2.0, 2.0]; // mean=2
                                      // rate=2, dt=1, n=4 → E[l]=4, p=1
        let p = sample_probability(2.0, 1.0, 4, Some(&w));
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
    fn incremental_n1_scales_by_w() {
        // rate=0.5, dt=1, n=1, w=2 → P = clamp(0.5*1*2, 0, 1) = 1
        let p = sample_probability(0.5, 1.0, 1, Some(&[2.0]));
        assert!((p - 1.0).abs() < 1e-12);
        // w=0.5 → P = 0.25
        let p2 = sample_probability(0.5, 1.0, 1, Some(&[0.5]));
        assert!((p2 - 0.25).abs() < 1e-12);
    }

    #[test]
    fn sample_count_matches_mask_cardinality_at_saturation() {
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        // Force p=1 → always n samples
        assert_eq!(sample_count(7, 100.0, 1.0, None, &mut rng), 7);
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        let mask = sample_mask(7, 100.0, 1.0, None, &mut rng);
        assert_eq!(mask.iter().filter(|&&b| b).count(), 7);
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
    fn higher_weight_more_likely_among_lowest_keys() {
        let mut hits = [0usize; 2];
        let mut singles = 0usize;
        for seed in 0..2000u64 {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            // mean(w)=1 → E[l]=rate·Δt=0.8, p=0.4; condition on exactly one sample
            let mask = sample_mask(2, 0.8, 1.0, Some(&[0.2, 1.8]), &mut rng);
            if mask.iter().filter(|&&b| b).count() != 1 {
                continue;
            }
            singles += 1;
            if mask[0] {
                hits[0] += 1;
            }
            if mask[1] {
                hits[1] += 1;
            }
        }
        assert!(
            singles > 100,
            "expected many single-sample draws, got {singles}"
        );
        assert!(
            hits[1] > hits[0] * 3,
            "high weight should be sampled much more often: hits={hits:?} singles={singles}"
        );
    }

    #[test]
    fn batch_time_non_positive() {
        assert_eq!(batch_time(1.0, 1.0), 0.0);
        assert_eq!(batch_time(2.0, 1.0), 0.0);
        assert!((batch_time(0.0, 1.5) - 1.5).abs() < 1e-12);
    }
}
