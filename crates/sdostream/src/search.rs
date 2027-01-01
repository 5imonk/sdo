// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rayon::prelude::*;
use sdo::ObserverIndex;

use crate::complementarity::{aggregate_ratios, ComplementarityRatioAgg};
use crate::config::OutlierScoreMode;
use crate::model::{seed_from_nearest, OutlierSettings, SdoStreamModel};

/// Absolute and/or relative outlier score for one point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutlierScores {
    pub absolute: Option<f64>,
    pub relative: Option<f64>,
}

impl OutlierScores {
    pub const EMPTY: Self = Self {
        absolute: None,
        relative: None,
    };

    /// Drop the component the output mode does not expose.
    pub fn masked(self, mode: OutlierScoreMode) -> Self {
        match mode {
            OutlierScoreMode::Both => self,
            OutlierScoreMode::Absolute => Self {
                absolute: self.absolute,
                relative: None,
            },
            OutlierScoreMode::Relative => Self {
                absolute: None,
                relative: self.relative,
            },
        }
    }
}

pub use sdo::search::{active_fraction, median_active_count};

/// One observer replace during sample (erase `removed`, insert `inserted`).
///
/// `affected` is the RkNN density/graph victim set (incl. `inserted`) used for selective
/// cutoff invalidation and mid-batch lazy `w(p)` refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplaceEvent {
    pub removed: ObserverIndex,
    pub inserted: ObserverIndex,
    pub affected: Vec<ObserverIndex>,
}

/// Phase 1: kNN with `x` neighbors into `nearest`.
///
/// Optional `seed` speeds repeated queries for the same needle after model changes.
pub fn query_point(
    model: &SdoStreamModel,
    point: &[f64],
    fit_only: bool,
    seed: Option<ObserverIndex>,
) -> Vec<(ObserverIndex, f64)> {
    // Request `x` neighbors (oversampling unused while filtered active kNN is primary).
    let x = model.x();
    if fit_only {
        model.knn(point, x, seed)
    } else {
        model.knn_active(point, x, seed)
    }
}

/// Re-query one point using the previous nearest list as seed hint.
pub fn requery_point(
    model: &SdoStreamModel,
    point: &[f64],
    fit_only: bool,
    previous: &[(ObserverIndex, f64)],
) -> Vec<(ObserverIndex, f64)> {
    let seed = seed_from_nearest(previous, |obs| model.has_observer(obs));
    query_point(model, point, fit_only, seed)
}

/// Patch `nearest` after observer replace events (Layer C).
///
/// Returns `true` if the list is complete and consistent; `false` → caller should full-requery.
/// A hole after dropping `removed` cannot be filled from the previous `x`-list alone: the
/// former `(x+1)`-th live observer may be closer than `inserted`. That case returns `false`.
pub fn try_patch_nearest(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    point: &[f64],
    fit_only: bool,
    replaces: &[ReplaceEvent],
) -> bool {
    if replaces.is_empty() {
        return nearest.iter().all(|&(o, _)| model.has_observer(o)) && nearest.len() >= model.x();
    }
    let x = model.x();
    for ev in replaces {
        nearest.retain(|&(o, _)| o != ev.removed);
        if nearest.len() < x {
            return false;
        }
        let include = fit_only || model.is_active(ev.inserted);
        if !include {
            continue;
        }
        let Some(d) = model.distance_point_to_observer(point, ev.inserted) else {
            return false;
        };
        let kth = nearest.get(x - 1).map(|(_, kd)| *kd);
        let should_insert = kth.map(|kd| d <= kd).unwrap_or(true);
        if !should_insert {
            continue;
        }
        // Insert sorted by distance (tie-break: lower observer index).
        let pos = nearest
            .iter()
            .position(|&(o, od)| d < od || (d == od && ev.inserted < o))
            .unwrap_or(nearest.len());
        nearest.insert(pos, (ev.inserted, d));
        if nearest.len() > x {
            nearest.truncate(x);
        }
    }
    nearest.len() >= x && nearest.iter().all(|&(o, _)| model.has_observer(o))
}

/// Patch when possible; otherwise seeded full re-query.
pub fn requery_point_with_replaces(
    model: &SdoStreamModel,
    point: &[f64],
    fit_only: bool,
    previous: &[(ObserverIndex, f64)],
    replaces: &[ReplaceEvent],
) -> Vec<(ObserverIndex, f64)> {
    let mut nearest = previous.to_vec();
    if try_patch_nearest(&mut nearest, model, point, fit_only, replaces) {
        return nearest;
    }
    requery_point(model, point, fit_only, previous)
}

/// Up to `count` active observers from `nearest`, preserving distance order.
pub(crate) fn active(
    nearest: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    count: usize,
) -> Vec<(ObserverIndex, f64)> {
    nearest
        .iter()
        .filter(|&&(obs, _)| model.is_active(obs))
        .take(count)
        .copied()
        .collect()
}

fn max(nearest: &[(ObserverIndex, f64)]) -> Option<f64> {
    nearest
        .iter()
        .map(|(_, d)| *d)
        .max_by(|a, b| a.partial_cmp(b).unwrap())
}

fn count_active(nearest: &[(ObserverIndex, f64)], model: &SdoStreamModel, need: usize) -> usize {
    nearest
        .iter()
        .filter(|&&(obs, _)| model.is_active(obs))
        .take(need)
        .count()
}

fn absolute_from_distances(
    distances: &[f64],
    agg: ComplementarityRatioAgg,
    x: usize,
) -> Option<f64> {
    if distances.is_empty() {
        return None;
    }
    if agg == ComplementarityRatioAgg::Median {
        let m = median_active_count(x).min(distances.len());
        return distances.get(m - 1).copied();
    }
    aggregate_ratios(distances, agg)
}

/// `tanh(γ · r)` with `γ = artanh(ref_prob) / ref_ratio`. In `(0, 1)` for finite `r > 0`.
pub(crate) fn relative_outlier_score(r: f64, scale: f64) -> Option<f64> {
    if !r.is_finite() || r < 0.0 {
        return None;
    }
    let p = (scale * r).tanh();
    (p.is_finite() && (0.0..=1.0).contains(&p)).then_some(p)
}

fn relative_from_neighbors(
    neighbors: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    settings: OutlierSettings,
) -> Option<f64> {
    let mut ratios = Vec::with_capacity(neighbors.len());
    for &(obs, d) in neighbors {
        if !d.is_finite() || d < 0.0 {
            continue;
        }
        let Some(c) = model.model_active_x_cutoff(obs) else {
            continue;
        };
        if c.is_finite() && c > 0.0 {
            ratios.push(d / c);
        }
    }
    let r = aggregate_ratios(&ratios, settings.relative_agg)?;
    relative_outlier_score(r, settings.relative_scale)
}

/// Per-observer fit `1 - p_ω` for label weighting. `p_ω` is the relative outlier probability.
pub fn observer_fits(
    neighbors: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
) -> Vec<(ObserverIndex, f64)> {
    let scale = model.outlier_settings().relative_scale;
    let mut out = Vec::with_capacity(neighbors.len());
    for &(obs, d) in neighbors {
        let fit = match model.model_active_x_cutoff(obs) {
            Some(c) if d.is_finite() && d >= 0.0 && c.is_finite() && c > 0.0 => {
                match relative_outlier_score(d / c, scale) {
                    Some(p) => (1.0 - p).clamp(0.0, 1.0),
                    None => 1.0,
                }
            }
            _ => 1.0,
        };
        out.push((obs, fit));
    }
    out
}

fn scores_from_active(
    active: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    settings: OutlierSettings,
    force_relative: bool,
) -> OutlierScores {
    let x = model.x();
    let want_abs = settings.mode != OutlierScoreMode::Relative;
    let want_rel = force_relative || settings.mode != OutlierScoreMode::Absolute;
    let distances: Vec<f64> = active.iter().map(|(_, d)| *d).collect();
    OutlierScores {
        absolute: want_abs
            .then(|| absolute_from_distances(&distances, settings.absolute_agg, x))
            .flatten(),
        relative: want_rel
            .then(|| relative_from_neighbors(active, model, settings))
            .flatten(),
    }
}

fn fallback_scores(nearest: &[(ObserverIndex, f64)], settings: OutlierSettings) -> OutlierScores {
    let d = max(nearest).unwrap_or(0.0);
    OutlierScores {
        absolute: (settings.mode != OutlierScoreMode::Relative).then_some(d),
        relative: None,
    }
}

fn gather_active<'a>(
    nearest: &'a [(ObserverIndex, f64)],
    model: &SdoStreamModel,
    point: &[f64],
    need: usize,
) -> Vec<(ObserverIndex, f64)> {
    if count_active(nearest, model, need) >= need {
        return active(nearest, model, need);
    }
    let seed = seed_from_nearest(nearest, |obs| model.has_observer(obs));
    let fresh = model.knn_active(point, need, seed);
    if fresh.len() >= need {
        fresh
    } else {
        active(nearest, model, need)
    }
}

/// Score from `nearest` when it already holds `need` actives; otherwise one active kNN.
///
/// `force_relative` computes the relative score even when the output mode is absolute
/// (cluster outlier labels). The returned `relative` is then still set; callers mask it.
pub fn score_for(
    nearest: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    point: &[f64],
    force_relative: bool,
) -> OutlierScores {
    let settings = model.outlier_settings();
    let need = if force_relative {
        model.x()
    } else {
        settings.neighbor_need(model.x())
    };
    let got = gather_active(nearest, model, point, need);
    if got.len() >= need
        || (!got.is_empty() && settings.absolute_agg == ComplementarityRatioAgg::Median)
    {
        return scores_from_active(&got, model, settings, force_relative);
    }
    let seed = seed_from_nearest(nearest, |obs| model.has_observer(obs));
    log::warn!("fewer than {need} actives in the tree, falling back to live neighbors");
    let fresh = model.knn(point, model.x(), seed);
    fallback_scores(&fresh, settings)
}

/// Phase 5: score from fresh `nearest` when it has enough actives; else seeded active requery.
pub fn score(
    nearest: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    point: &[f64],
) -> OutlierScores {
    let settings = model.outlier_settings();
    let need = settings.neighbor_need(model.x());
    let got = gather_active(nearest, model, point, need);
    if got.len() >= need
        || (!got.is_empty() && settings.absolute_agg == ComplementarityRatioAgg::Median)
    {
        scores_from_active(&got, model, settings, false)
    } else {
        let seed = seed_from_nearest(nearest, |obs| model.has_observer(obs));
        log::warn!("fewer than {need} actives in the tree, falling back to live neighbors");
        let fresh = model.knn(point, model.x(), seed);
        fallback_scores(&fresh, settings)
    }
}

/// Score one point via active kNN.
pub fn query_and_score(model: &SdoStreamModel, point: &[f64]) -> OutlierScores {
    score(&[], model, point)
}

/// Parallel read-only scores for a row-major batch.
pub fn score_chunk(
    model: &mut SdoStreamModel,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    now: f64,
) -> Vec<OutlierScores> {
    model.fit(now);
    if model.outlier_settings().mode != OutlierScoreMode::Absolute {
        model.ensure_active_outlier_cutoffs();
    }
    let model = &*model;
    let score_row = |i: usize| {
        let start = i * n_cols;
        let row = &data[start..start + n_cols];
        query_and_score(model, row)
    };
    if n_rows <= 1 {
        (0..n_rows).map(score_row).collect()
    } else {
        (0..n_rows).into_par_iter().map(score_row).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn seed_from_nearest_skips_dead() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![1.0, 1.0]),
        };
        let config = crate::SdoStreamConfig::new(2, 1, 0.0, 0, 10.0, 1).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        let live = model.observer_indices()[0];
        let nearest = vec![(999, 0.1), (live, 0.2)];
        assert_eq!(
            seed_from_nearest(&nearest, |obs| model.has_observer(obs)),
            Some(live)
        );
    }

    #[test]
    fn score_point_matches_manual_active_median() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0, 4.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![10.0, 9.0, 8.0, 1.0, 0.5]),
        };
        let config = crate::SdoStreamConfig::new(5, 3, 0.4, 0, 10.0, 1).with_initial(initial);

        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();

        assert!(model.k_idle() >= 1);
        assert!(model.n_active_observers() < model.k());
        model.fit(0.0);

        for point in [[0.25], [1.5], [3.5], [-1.0]] {
            let scored = query_and_score(&model, &point).absolute.unwrap();
            let m = median_active_count(model.x());
            let manual = model.knn_active(&point, m, None)[m - 1].1;
            assert!(
                (scored - manual).abs() < 1e-12,
                "point={point:?}: score_point={scored} vs manual={manual}"
            );
        }
    }

    #[test]
    fn relative_score_matches_ref_prob_at_ref_ratio() {
        let prob = 0.5_f64;
        let ratio = 5.0_f64;
        let scale = prob.atanh() / ratio;
        let at = relative_outlier_score(ratio, scale).unwrap();
        assert!((at - prob).abs() < 1e-12);
        let below = relative_outlier_score(1.0, scale).unwrap();
        let above = relative_outlier_score(20.0, scale).unwrap();
        assert!(below > 0.0 && below < prob && above > prob && above < 1.0);
    }
}
