use rayon::prelude::*;
use sdo::{median_distances, ObserverIndex, SdoError};

use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;

pub use sdo::search::{active_fraction, candidate_k, candidate_k_from, median_active_count};

pub fn stream_candidate_k(model: &SdoStreamModel) -> usize {
    candidate_k_from(model.k(), model.n_active_observers(), model.x())
}

pub fn knn_need(config: &SdoStreamConfig, model: &SdoStreamModel) -> usize {
    let x = config.x();
    let y = stream_candidate_k(model);
    x.max(y)
}

/// Phase 1: kNN with `y = max(x, candidate_k)` neighbors.
pub fn query_row(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
) -> Vec<(ObserverIndex, f64)> {
    model.knn(point, knn_need(config, model))
}

/// First `x` spatially nearest entries from `nearest` (sorted by distance).
pub(crate) fn nearest_x<'a>(
    nearest: &'a [(ObserverIndex, f64)],
    x: usize,
) -> &'a [(ObserverIndex, f64)] {
    let end = x.min(nearest.len());
    &nearest[..end]
}

/// Up to `count` active observers from `nearest`, preserving distance order.
pub(crate) fn nearest_active_x(
    model: &SdoStreamModel,
    nearest: &[(ObserverIndex, f64)],
    count: usize,
) -> Vec<(ObserverIndex, f64)> {
    nearest
        .iter()
        .filter(|&&(obs, _)| model.is_active(obs))
        .take(count)
        .copied()
        .collect()
}

fn observer_distance(model: &SdoStreamModel, obs: ObserverIndex, point: &[f64]) -> f64 {
    let coords = model.core.coords(obs).expect("observer coords");
    coords
        .iter()
        .zip(point.iter())
        .map(|(a, b)| {
            let d = a - b;
            d * d
        })
        .sum::<f64>()
        .sqrt()
}

fn farthest_dist(nearest: &[(ObserverIndex, f64)]) -> Option<f64> {
    nearest
        .iter()
        .map(|(_, d)| *d)
        .max_by(|a, b| a.partial_cmp(b).unwrap())
}

fn insert_into_sorted_nearest(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    obs: ObserverIndex,
    dist: f64,
) {
    nearest.push((obs, dist));
    nearest.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
}

fn incorporate_batch_new_observers(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    point: &[f64],
    batch_new: &[ObserverIndex],
) {
    for &obs in batch_new {
        if !model.has_observer(obs) {
            continue;
        }
        let d_new = observer_distance(model, obs, point);
        let insert_new = farthest_dist(nearest)
            .map(|d_far| d_new < d_far)
            .unwrap_or(true);
        if insert_new {
            insert_into_sorted_nearest(nearest, obs, d_new);
        }
    }
}

fn count_active_in_nearest(
    model: &SdoStreamModel,
    nearest: &[(ObserverIndex, f64)],
    need: usize,
) -> usize {
    nearest
        .iter()
        .filter(|&&(obs, _)| model.is_active(obs))
        .take(need)
        .count()
}

/// Repair `nearest` after batch sample/replace: incorporate batch inserts, drop stale.
pub fn repair_nearest(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    point: &[f64],
    batch_new: &[ObserverIndex],
) {
    incorporate_batch_new_observers(nearest, model, point, batch_new);
    nearest.retain(|&(obs, _)| model.has_observer(obs));
}

/// Score from active neighbors in order (typically `nearest_active_x`).
pub fn score_from_active_nearest(
    model: &SdoStreamModel,
    active_nearest: &[(ObserverIndex, f64)],
) -> Result<f64, SdoError> {
    let m = median_active_count(model.x());
    let mut distances = Vec::with_capacity(m);

    for &(_, d) in active_nearest {
        distances.push(d);
        if distances.len() == m {
            break;
        }
    }

    if distances.len() < m {
        return Err(SdoError::InsufficientActiveNeighbors {
            needed: m,
            found: distances.len(),
        });
    }

    Ok(median_distances(&mut distances))
}

/// Score from active neighbors; fallback median over `nearest_x(nearest, x)`.
pub fn score_from_nearest_or_fallback(
    model: &SdoStreamModel,
    nearest: &[(ObserverIndex, f64)],
    x: usize,
) -> f64 {
    let m = median_active_count(model.x());
    let active = nearest_active_x(model, nearest, m);
    score_from_active_nearest(model, &active).unwrap_or_else(|_| {
        let nx = nearest_x(nearest, x);
        let mut distances: Vec<f64> = nx.iter().map(|(_, d)| *d).collect();
        if distances.is_empty() {
            0.0
        } else {
            median_distances(&mut distances)
        }
    })
}

/// Phase 5: score from repaired `nearest`; requery if short or too few active neighbors.
pub fn predict_score_cached(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    nearest: &[(ObserverIndex, f64)],
) -> f64 {
    let x = model.x();
    let m = median_active_count(x);

    let refreshed = if nearest.len() < x {
        model.knn(point, knn_need(config, model))
    } else {
        Vec::new()
    };
    let nearest = if nearest.len() < x {
        refreshed.as_slice()
    } else {
        nearest
    };

    if count_active_in_nearest(model, nearest, m) >= m {
        return score_from_nearest_or_fallback(model, nearest, x);
    }

    let nx = nearest_x(nearest, x);
    if count_active_in_nearest(model, nx, m) >= m {
        return score_from_nearest_or_fallback(model, nearest, x);
    }

    let fresh = model.knn(point, knn_need(config, model));
    score_from_nearest_or_fallback(model, &fresh, x)
}

/// Score one point via M-Tree kNN (read-only, no batch phases).
pub fn predict_score(model: &SdoStreamModel, config: &SdoStreamConfig, point: &[f64]) -> f64 {
    predict_score_cached(model, config, point, &[])
}

/// Parallel read-only scores for a row-major batch.
pub fn predict_score_chunk(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
) -> Vec<f64> {
    (0..n_rows)
        .into_par_iter()
        .map(|i| {
            let start = i * n_cols;
            let row = &data[start..start + n_cols];
            predict_score(model, config, row)
        })
        .collect()
}
