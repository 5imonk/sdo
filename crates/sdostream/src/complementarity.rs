//! Complementarity weights for sampling (`w(p)`) and observe hits (`w(o)`).
//!
//! ```text
//! r = max_j d(·, o_j) / cutoff_x(o_j)
//! γ = artanh(1 / max_weight) / neutral_ratio
//! w = max_weight · tanh(γ · r)
//! ```
//!
//! At `r = neutral_ratio`, `w = 1`. Values lie in `(0, max_weight)`.

use std::collections::HashMap;

use sdo::ObserverIndex;

use crate::model::SdoStreamModel;

/// Neutral sampling/observe weight used for cold start and missing geometry.
pub const NEUTRAL_WEIGHT: f64 = 1.0;

/// Precomputed activation constants from user parameters.
#[derive(Debug, Clone, Copy)]
pub struct ComplementarityParams {
    pub max_weight: f64,
    /// `γ = artanh(1 / max_weight) / neutral_ratio`.
    pub scale: f64,
}

impl ComplementarityParams {
    /// Caller must ensure `neutral_ratio > 0` and `max_weight > 1`.
    pub fn new(neutral_ratio: f64, max_weight: f64) -> Self {
        debug_assert!(neutral_ratio > 0.0 && neutral_ratio.is_finite());
        debug_assert!(max_weight > 1.0 && max_weight.is_finite());
        Self {
            max_weight,
            scale: (1.0 / max_weight).atanh() / neutral_ratio,
        }
    }
}

/// Complementarity ratio `r` and weight `w` from neighbor distances and per-neighbor cutoffs.
pub fn complementarity_ratio_and_weight(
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

/// Complementarity weight from neighbor distances and per-neighbor cutoffs.
pub fn complementarity_weight(
    neighbors: &[(ObserverIndex, f64)],
    cutoff_x: impl FnMut(ObserverIndex) -> Option<f64>,
    params: ComplementarityParams,
) -> f64 {
    complementarity_ratio_and_weight(neighbors, cutoff_x, params).1
}

/// Sampling weight `w(p)` for one point against the model's density cache.
pub fn point_complementarity_weight(
    model: &SdoStreamModel,
    point: &[f64],
    neutral_ratio: f64,
    max_weight: f64,
) -> f64 {
    let x = model.x();
    let neighbors = model.knn(point, x);
    complementarity_weight(
        &neighbors,
        |obs| model.model_density(obs),
        ComplementarityParams::new(neutral_ratio, max_weight),
    )
}

/// Sampling weights `w(p)` for a batch of points.
pub fn point_complementarity_weights(
    model: &SdoStreamModel,
    points: &[&[f64]],
    neutral_ratio: f64,
    max_weight: f64,
) -> Vec<f64> {
    points
        .iter()
        .map(|p| point_complementarity_weight(model, p, neutral_ratio, max_weight))
        .collect()
}

/// Sampling weights `w(p)` from precomputed neighbor lists (no kNN).
pub fn point_complementarity_weights_from_nearest(
    model: &SdoStreamModel,
    nearest: &[Vec<(ObserverIndex, f64)>],
    neutral_ratio: f64,
    max_weight: f64,
) -> Vec<f64> {
    let params = ComplementarityParams::new(neutral_ratio, max_weight);
    nearest
        .iter()
        .map(|neighbors| {
            complementarity_weight(neighbors, |obs| model.model_density(obs), params)
        })
        .collect()
}

/// Observe/hit weight `w(o)` for one observer from the density cache.
pub fn observer_complementarity_weight(
    model: &SdoStreamModel,
    obs: ObserverIndex,
    neutral_ratio: f64,
    max_weight: f64,
) -> f64 {
    let x = model.x();
    let Some(neighbors) = model.density_nearest(obs, x) else {
        return NEUTRAL_WEIGHT;
    };
    complementarity_weight(
        &neighbors,
        |other| model.model_density(other),
        ComplementarityParams::new(neutral_ratio, max_weight),
    )
}

/// Precompute `w(o)` for every live observer.
pub fn observer_complementarity_weights(
    model: &SdoStreamModel,
    neutral_ratio: f64,
    max_weight: f64,
) -> HashMap<ObserverIndex, f64> {
    let params = ComplementarityParams::new(neutral_ratio, max_weight);
    let x = model.x();
    model
        .observer_indices()
        .into_iter()
        .map(|obs| {
            let w = match model.density_nearest(obs, x) {
                Some(neighbors) => {
                    complementarity_weight(&neighbors, |other| model.model_density(other), params)
                }
                None => NEUTRAL_WEIGHT,
            };
            (obs, w)
        })
        .collect()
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
    fn cold_start_is_neutral() {
        let p = params(1.0, 2.0);
        let (r, w) = complementarity_ratio_and_weight(&[], fixed_cutoff(1.0), p);
        assert!(r.is_none());
        assert!((w - NEUTRAL_WEIGHT).abs() < 1e-12);
    }
}
