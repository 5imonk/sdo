//! Complementarity weights for sampling (`w(p)`) and observe hits (`w(o)`).
//!
//! ```text
//! r = max_j d(·, o_j) / cutoff_x(o_j)
//! γ = artanh(1 / max_weight) / neutral_ratio
//! w = max_weight · tanh(γ · r)
//! ```
//!
//! At `r = neutral_ratio`, `w = 1`. Values lie in `(0, max_weight)`.

use sdo::ObserverIndex;

/// Neutral sampling/observe weight used for cold start and missing geometry.
pub(crate) const NEUTRAL_WEIGHT: f64 = 1.0;

/// Precomputed activation constants from user parameters.
///
/// `scale` (`γ`) and `max_weight` are fixed for a config; build once per batch/call site.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ComplementarityParams {
    /// Asymptotic maximum weight.
    pub max_weight: f64,
    /// `γ = artanh(1 / max_weight) / neutral_ratio`.
    pub scale: f64,
}

impl ComplementarityParams {
    /// Caller must ensure `neutral_ratio > 0` and `max_weight > 1`.
    pub(crate) fn new(neutral_ratio: f64, max_weight: f64) -> Self {
        debug_assert!(neutral_ratio > 0.0 && neutral_ratio.is_finite());
        debug_assert!(max_weight > 1.0 && max_weight.is_finite());
        Self {
            max_weight,
            scale: (1.0 / max_weight).atanh() / neutral_ratio,
        }
    }
}

/// Complementarity ratio `r` and weight `w` from neighbor distances and per-neighbor `cutoff_x`.
///
/// `neighbors` are `(observer, distance)` pairs (the `x` nearest of the query entity).
/// `r` is the **maximum** of `d / cutoff_x(o)` over valid neighbors.
/// `cutoff_x` maps each neighbor to its density cutoff; `None` / non-positive cutoffs are skipped.
/// Returns `(None, NEUTRAL_WEIGHT)` when no valid ratio exists.
pub(crate) fn complementarity_ratio_and_weight(
    neighbors: &[(ObserverIndex, f64)],
    mut cutoff_x: impl FnMut(ObserverIndex) -> Option<f64>,
    params: ComplementarityParams,
) -> (Option<f64>, f64) {
    let mut max_ratio = f64::NEG_INFINITY;
    for &(obs, d) in neighbors {
        if !d.is_finite() || d < 0.0 {
            continue;
        }
        let Some(c) = cutoff_x(obs) else {
            continue;
        };
        if !c.is_finite() || c <= 0.0 {
            continue;
        }
        max_ratio = max_ratio.max(d / c);
    }
    if !max_ratio.is_finite() {
        return (None, NEUTRAL_WEIGHT);
    }
    let w = params.max_weight * (params.scale * max_ratio).tanh();
    if w.is_finite() && w > 0.0 {
        (Some(max_ratio), w)
    } else {
        (None, NEUTRAL_WEIGHT)
    }
}

/// Complementarity weight from neighbor distances and per-neighbor `cutoff_x`.
pub(crate) fn complementarity_weight(
    neighbors: &[(ObserverIndex, f64)],
    cutoff_x: impl FnMut(ObserverIndex) -> Option<f64>,
    params: ComplementarityParams,
) -> f64 {
    complementarity_ratio_and_weight(neighbors, cutoff_x, params).1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_cutoff(c: f64) -> impl FnMut(ObserverIndex) -> Option<f64> {
        move |_| Some(c)
    }

    fn params(neutral_ratio: f64, max_weight: f64) -> ComplementarityParams {
        ComplementarityParams::new(neutral_ratio, max_weight)
    }

    #[test]
    fn neutral_ratio_maps_to_unit_weight() {
        let neighbors = [(0usize, 1.0)];
        let w = complementarity_weight(&neighbors, fixed_cutoff(1.0), params(1.0, 2.0));
        assert!((w - 1.0).abs() < 1e-12, "w={w}");
    }

    #[test]
    fn custom_max_weight_still_neutral_at_ratio() {
        let neighbors = [(0usize, 2.0)];
        // r = 2/1 = 2, neutral_ratio = 2 → w = 1 for any max_weight > 1
        let w = complementarity_weight(&neighbors, fixed_cutoff(1.0), params(2.0, 4.0));
        assert!((w - 1.0).abs() < 1e-12, "w={w}");
    }

    #[test]
    fn closer_than_neutral_is_below_one() {
        let neighbors = [(0usize, 0.25)];
        let w = complementarity_weight(&neighbors, fixed_cutoff(1.0), params(1.0, 2.0));
        assert!(w < 1.0 && w > 0.0, "w={w}");
    }

    #[test]
    fn farther_than_neutral_is_above_one() {
        let neighbors = [(0usize, 4.0)];
        let w = complementarity_weight(&neighbors, fixed_cutoff(1.0), params(1.0, 2.0));
        assert!(w > 1.0 && w < 2.0, "w={w}");
    }

    #[test]
    fn uses_maximum_ratio_across_neighbors() {
        let neighbors = [(0usize, 4.0), (1usize, 0.5)];
        let p = params(1.0, 2.0);
        let (r, w) = complementarity_ratio_and_weight(&neighbors, |_| Some(1.0), p);
        let (r_far, only_far) =
            complementarity_ratio_and_weight(&[(0usize, 4.0)], fixed_cutoff(1.0), p);
        assert_eq!(r, Some(4.0));
        assert_eq!(r_far, Some(4.0));
        assert!((w - only_far).abs() < 1e-12, "w={w} only_far={only_far}");
    }

    #[test]
    fn cold_start_is_neutral() {
        let p = params(1.0, 2.0);
        let (r, w) = complementarity_ratio_and_weight(&[], fixed_cutoff(1.0), p);
        assert!(r.is_none());
        assert!((w - NEUTRAL_WEIGHT).abs() < 1e-12);
        let (r2, w2) = complementarity_ratio_and_weight(&[(0usize, 1.0)], |_| None, p);
        assert!(r2.is_none());
        assert!((w2 - NEUTRAL_WEIGHT).abs() < 1e-12);
    }
}
