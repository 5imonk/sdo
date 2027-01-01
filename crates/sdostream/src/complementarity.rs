// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Complementarity weights for sampling (`w(p)`) and observe hits (`w(o)`).
//!
//! The relative outlier score is a separate probability curve
//! (`outlier_ref_prob`, `outlier_ref_ratio`); it does not use these weights.
//!
//! ```text
//! r = agg_j ( d(·, o_j) / cutoff_x(o_j) )
//! γ = artanh(1 / max_weight) / neutral_ratio
//! w = max_weight · tanh(γ · r)
//! ```
//!
//! Default aggregation is [`ComplementarityRatioAgg::GeometricMean`].
//! At `r = neutral_ratio`, `w = 1`. Values lie in `(0, max_weight)`.

use std::collections::HashMap;

use sdo::ObserverIndex;

use crate::cutoff::median_f64;
use crate::model::SdoStreamModel;

/// Neutral sampling/observe weight used for cold start and missing geometry.
pub const NEUTRAL_WEIGHT: f64 = 1.0;

/// How neighbor density ratios `d / cutoff_x` are reduced to a single `r`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComplementarityRatioAgg {
    Max,
    Min,
    Mean,
    Median,
    #[default]
    GeometricMean,
}

/// Precomputed activation constants from user parameters.
#[derive(Debug, Clone, Copy)]
pub struct ComplementarityParams {
    pub max_weight: f64,
    /// `γ = artanh(1 / max_weight) / neutral_ratio`.
    pub scale: f64,
    pub agg: ComplementarityRatioAgg,
}

impl ComplementarityParams {
    /// Caller must ensure `neutral_ratio > 0` and `max_weight > 1`.
    pub fn new(neutral_ratio: f64, max_weight: f64, agg: ComplementarityRatioAgg) -> Self {
        debug_assert!(neutral_ratio > 0.0 && neutral_ratio.is_finite());
        debug_assert!(max_weight > 1.0 && max_weight.is_finite());
        Self {
            max_weight,
            scale: (1.0 / max_weight).atanh() / neutral_ratio,
            agg,
        }
    }
}

pub fn aggregate_ratios(ratios: &[f64], agg: ComplementarityRatioAgg) -> Option<f64> {
    if ratios.is_empty() {
        return None;
    }
    let r = match agg {
        ComplementarityRatioAgg::Max => ratios.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        ComplementarityRatioAgg::Min => ratios.iter().copied().fold(f64::INFINITY, f64::min),
        ComplementarityRatioAgg::Mean => {
            let sum: f64 = ratios.iter().sum();
            sum / ratios.len() as f64
        }
        ComplementarityRatioAgg::Median => {
            let mut buf = ratios.to_vec();
            median_f64(&mut buf)
        }
        ComplementarityRatioAgg::GeometricMean => {
            // Only strictly positive ratios; empty → cold.
            let mut log_sum = 0.0;
            let mut n = 0usize;
            for &r in ratios {
                if r > 0.0 && r.is_finite() {
                    log_sum += r.ln();
                    n += 1;
                }
            }
            if n == 0 {
                return None;
            }
            (log_sum / n as f64).exp()
        }
    };
    if r.is_finite() {
        Some(r)
    } else {
        None
    }
}

/// Complementarity ratio `r` and weight `w` from neighbor distances and per-neighbor cutoffs.
pub fn complementarity_ratio_and_weight(
    neighbors: &[(ObserverIndex, f64)],
    mut cutoff_x: impl FnMut(ObserverIndex) -> Option<f64>,
    params: ComplementarityParams,
) -> (Option<f64>, f64) {
    let mut ratios = Vec::with_capacity(neighbors.len());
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
        ratios.push(d / c);
    }
    let Some(r) = aggregate_ratios(&ratios, params.agg) else {
        return (None, NEUTRAL_WEIGHT);
    };
    let w = params.max_weight * (params.scale * r).tanh();
    if w.is_finite() && w > 0.0 {
        (Some(r), w)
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
    agg: ComplementarityRatioAgg,
) -> f64 {
    let x = model.x();
    let neighbors = model.knn(point, x, None);
    complementarity_weight(
        &neighbors,
        |obs| model.model_density(obs),
        ComplementarityParams::new(neutral_ratio, max_weight, agg),
    )
}

/// Sampling weights `w(p)` for a batch of points.
pub fn point_complementarity_weights(
    model: &SdoStreamModel,
    points: &[&[f64]],
    neutral_ratio: f64,
    max_weight: f64,
    agg: ComplementarityRatioAgg,
) -> Vec<f64> {
    points
        .iter()
        .map(|p| point_complementarity_weight(model, p, neutral_ratio, max_weight, agg))
        .collect()
}

/// Sampling weights `w(p)` from precomputed neighbor lists (no kNN).
pub fn point_complementarity_weights_from_nearest(
    model: &SdoStreamModel,
    nearest: &[Vec<(ObserverIndex, f64)>],
    neutral_ratio: f64,
    max_weight: f64,
    agg: ComplementarityRatioAgg,
) -> Vec<f64> {
    let params = ComplementarityParams::new(neutral_ratio, max_weight, agg);
    nearest
        .iter()
        .map(|neighbors| complementarity_weight(neighbors, |obs| model.model_density(obs), params))
        .collect()
}

/// Observe/hit weight `w(o)` for one observer from the density cache.
pub fn observer_complementarity_weight(
    model: &SdoStreamModel,
    obs: ObserverIndex,
    neutral_ratio: f64,
    max_weight: f64,
    agg: ComplementarityRatioAgg,
) -> f64 {
    let x = model.x();
    let Some(neighbors) = model.knn_from_observer(obs, x, false) else {
        return NEUTRAL_WEIGHT;
    };
    complementarity_weight(
        &neighbors,
        |other| model.model_density(other),
        ComplementarityParams::new(neutral_ratio, max_weight, agg),
    )
}

/// Precompute `w(o)` for every live observer.
pub fn observer_complementarity_weights(
    model: &SdoStreamModel,
    neutral_ratio: f64,
    max_weight: f64,
    agg: ComplementarityRatioAgg,
) -> HashMap<ObserverIndex, f64> {
    let params = ComplementarityParams::new(neutral_ratio, max_weight, agg);
    let x = model.x();
    model
        .observer_indices()
        .into_iter()
        .map(|obs| {
            let w = match model.knn_from_observer(obs, x, false) {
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

    fn params(
        neutral_ratio: f64,
        max_weight: f64,
        agg: ComplementarityRatioAgg,
    ) -> ComplementarityParams {
        ComplementarityParams::new(neutral_ratio, max_weight, agg)
    }

    #[test]
    fn neutral_ratio_maps_to_unit_weight() {
        let neighbors = [(0usize, 1.0)];
        let w = complementarity_weight(
            &neighbors,
            fixed_cutoff(1.0),
            params(1.0, 2.0, ComplementarityRatioAgg::GeometricMean),
        );
        assert!((w - 1.0).abs() < 1e-12, "w={w}");
    }

    #[test]
    fn cold_start_is_neutral() {
        let p = params(1.0, 2.0, ComplementarityRatioAgg::GeometricMean);
        let (r, w) = complementarity_ratio_and_weight(&[], fixed_cutoff(1.0), p);
        assert!(r.is_none());
        assert!((w - NEUTRAL_WEIGHT).abs() < 1e-12);
    }

    #[test]
    fn ratio_agg_variants() {
        // Distances 1,2,4 with cutoff 1 → ratios 1,2,4.
        let neighbors = [(0usize, 1.0), (1usize, 2.0), (2usize, 4.0)];
        let cut = fixed_cutoff(1.0);

        let (r_max, _) = complementarity_ratio_and_weight(
            &neighbors,
            cut,
            params(1.0, 2.0, ComplementarityRatioAgg::Max),
        );
        assert!((r_max.unwrap() - 4.0).abs() < 1e-12);

        let (r_min, _) = complementarity_ratio_and_weight(
            &neighbors,
            fixed_cutoff(1.0),
            params(1.0, 2.0, ComplementarityRatioAgg::Min),
        );
        assert!((r_min.unwrap() - 1.0).abs() < 1e-12);

        let (r_mean, _) = complementarity_ratio_and_weight(
            &neighbors,
            fixed_cutoff(1.0),
            params(1.0, 2.0, ComplementarityRatioAgg::Mean),
        );
        assert!((r_mean.unwrap() - (1.0 + 2.0 + 4.0) / 3.0).abs() < 1e-12);

        let (r_med, _) = complementarity_ratio_and_weight(
            &neighbors,
            fixed_cutoff(1.0),
            params(1.0, 2.0, ComplementarityRatioAgg::Median),
        );
        assert!((r_med.unwrap() - 2.0).abs() < 1e-12);

        let (r_geo, _) = complementarity_ratio_and_weight(
            &neighbors,
            fixed_cutoff(1.0),
            params(1.0, 2.0, ComplementarityRatioAgg::GeometricMean),
        );
        assert!((r_geo.unwrap() - 2.0).abs() < 1e-12); // (1*2*4)^(1/3) = 2
    }

    #[test]
    fn geometric_mean_neutral_at_unit_ratios() {
        let neighbors = [(0usize, 1.0), (1usize, 1.0)];
        let w = complementarity_weight(
            &neighbors,
            fixed_cutoff(1.0),
            params(1.0, 2.0, ComplementarityRatioAgg::GeometricMean),
        );
        assert!((w - 1.0).abs() < 1e-12, "w={w}");
    }
}
