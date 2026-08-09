use rayon::prelude::*;
use sdo::{ObserverIndex, SdoError};

use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;

pub use sdo::search::{active_fraction, candidate_k, candidate_k_from, median_active_count};

pub fn stream_candidate_k(model: &SdoStreamModel) -> usize {
    candidate_k_from(model.k(), model.n_active_observers(), model.x())
}

pub fn knn_need(config: &SdoStreamConfig, model: &SdoStreamModel) -> usize {
    let x = config.x();
    if config.maintain_active_tree() {
        return x;
    }
    let y = stream_candidate_k(model);
    x.max(y)
}

/// Phase 1: kNN with `y = max(x, candidate_k)` neighbors (or just `x` when active tree is on).
pub fn query_row(
    model: &SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
) -> Vec<(ObserverIndex, f64)> {
    model.knn(point, knn_need(config, model))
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

// Incorporate batch new observers into the nearest list.
fn insert_sampled_observers(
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
            nearest.push((obs, d_new));
            // insert_into_sorted_nearest(nearest, obs, d_new);
        }
    }
    nearest.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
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
pub fn update_nearest(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    point: &[f64],
    batch_new: &[ObserverIndex],
) {
    insert_sampled_observers(nearest, model, point, batch_new);
    nearest.retain(|&(obs, _)| model.has_observer(obs));
}

/// Score from active neighbors in order (typically `nearest_active_x`): distance at index `m-1`.
pub fn score_from_nearest_active(
    model: &SdoStreamModel,
    active_nearest: &[(ObserverIndex, f64)],
) -> Result<f64, SdoError> {
    let m = median_active_count(model.x());
    if active_nearest.len() < m {
        return Err(SdoError::InsufficientActiveNeighbors {
            needed: m,
            found: active_nearest.len(),
        });
    }
    Ok(active_nearest[m - 1].1)
}

/// Score with active `nearest(m)` when `>= m` actives; else farthest distance in `nearest`
/// (active or idle).
pub fn score_from_nearest_active_or_fallback(
    model: &SdoStreamModel,
    nearest: &[(ObserverIndex, f64)],
    x: usize,
) -> f64 {
    let m = median_active_count(x);
    let active = nearest_active_x(model, nearest, m);
    if active.len() >= m {
        return score_from_nearest_active(model, &active).expect("m active distances");
    }

    farthest_dist(nearest).unwrap_or(0.0)
}

fn score_from_active_tree(model: &SdoStreamModel, point: &[f64]) -> Option<f64> {
    let m = median_active_count(model.x());
    let active = model.knn_active(point, m);
    if active.len() < m {
        return None;
    }
    Some(score_from_nearest_active(model, &active).expect("m active distances"))
}

/// Phase 5: score from repaired `nearest`; requery if short or fewer than `m` actives.
///
/// When the active M-Tree is maintained, scores via `knn_active(m)` (nearest list unused for score).
pub fn score_point_cached(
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
        let active = nearest_active_x(model, nearest, m);
        return score_from_nearest_active(model, &active).expect("m active distances");
    }

    let fresh = model.knn(point, knn_need(config, model));
    score_from_nearest_active_or_fallback(model, &fresh, x)
}

/// Score one point via M-Tree kNN (read-only, no batch phases).
pub fn score_point(model: &SdoStreamModel, config: &SdoStreamConfig, point: &[f64]) -> f64 {
    if model.maintain_active_tree() {
        if let Some(score) = score_from_active_tree(model, point) {
            return score;
        }
    }
    // Rare: fewer than m actives in the tree — fall back to live neighbors.
    log::warn!("fewer than m actives in the tree, falling back to live neighbors");
    let fresh = model.knn(point, knn_need(config, model));
    return score_from_nearest_active_or_fallback(model, &fresh, model.x());
}

/// Parallel read-only scores for a row-major batch.
pub fn predict_score_chunk(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
) -> Vec<f64> {
    model.ensure_active_threshold();
    let model = &*model;
    (0..n_rows)
        .into_par_iter()
        .map(|i| {
            let start = i * n_cols;
            let row = &data[start..start + n_cols];
            score_point(model, config, row)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn knn_need_is_x_when_active_tree_enabled() {
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let config = SdoStreamConfig::new(10, 3, 0.3, 0, 10.0, 2).with_maintain_active_tree(true);
        let model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        assert_eq!(knn_need(&config, &model), 3);

        let config_off = SdoStreamConfig::new(10, 3, 0.3, 0, 10.0, 2);
        assert_eq!(
            knn_need(&config_off, &model),
            3.max(stream_candidate_k(&model))
        );
        assert!(knn_need(&config_off, &model) >= 3);
    }

    #[test]
    fn score_point_uncached_parity_live_vs_active_tree() {
        // k=5, x=3, rho=0.4 → idle slots; knn_need without flag is k (exact oversample).
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0, 4.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![10.0, 9.0, 8.0, 1.0, 0.5]),
        };
        let config_off = SdoStreamConfig::new(5, 3, 0.4, 0, 10.0, 1).with_initial(initial.clone());
        let config_on = config_off.clone().with_maintain_active_tree(true);

        let mut rng_off = ChaCha8Rng::seed_from_u64(0);
        let mut rng_on = ChaCha8Rng::seed_from_u64(0);
        let mut model_off = SdoStreamModel::from_initial(&config_off, &mut rng_off).unwrap();
        let mut model_on = SdoStreamModel::from_initial(&config_on, &mut rng_on).unwrap();

        assert!(model_off.k_idle() >= 1);
        assert!(model_off.n_active_observers() < model_off.k());
        assert!(stream_candidate_k(&model_off) > model_off.x());
        assert_eq!(knn_need(&config_off, &model_off), model_off.k());

        model_off.ensure_active_threshold();
        model_on.ensure_active_threshold();

        for point in [[0.25], [1.5], [3.5], [-1.0]] {
            let a = score_point(&model_off, &config_off, &point);
            let b = score_point(&model_on, &config_on, &point);
            assert!(
                (a - b).abs() < 1e-12,
                "point={point:?}: live_fallback={a} vs active_tree={b}"
            );
        }
    }
}
