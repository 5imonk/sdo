use rayon::prelude::*;
use sdo::{ObserverIndex, SdoError};

use crate::model::SdoStreamModel;

pub use sdo::search::{active_fraction, median_active_count, oversampling_x};

/// Phase 1: kNN with `x` neighbors into `nearest`.
pub fn query_row(
    model: &SdoStreamModel,
    point: &[f64],
    fit_only: bool,
) -> Vec<(ObserverIndex, f64)> {
    if fit_only {
        model.knn(point, oversampling_x(&model.core))
    } else {
        model.knn_active(point, oversampling_x(&model.core))
    }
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

/// Nearest order: smaller distance first; on tie prefer older observer (smaller index).
fn nearest_cmp(a: &(ObserverIndex, f64), b: &(ObserverIndex, f64)) -> std::cmp::Ordering {
    a.1.partial_cmp(&b.1)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| a.0.cmp(&b.0))
}

// Incorporate batch new observers into the nearest list.
fn insert_sampled_observers(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    point: &[f64],
    farthest_neighbor: (ObserverIndex, f64),
    batch_new: &[ObserverIndex],
) {
    for &obs in batch_new {
        if !model.has_observer(obs) {
            continue;
        }
        let d_new = observer_distance(model, obs, point);
        let candidate = (obs, d_new);
        let insert_new = nearest_cmp(&candidate, &farthest_neighbor) == std::cmp::Ordering::Less;
        if insert_new {
            nearest.push(candidate);
        }
    }
    nearest.sort_by(nearest_cmp);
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

/// Repair `nearest` after batch sample/replace: insert closer batch-new first, then drop stale.
pub fn update_nearest(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    point: &[f64],
    batch_new: &[ObserverIndex],
) {
    // Sorted ascending: last entry is farthest. Empty → accept all inserts.
    let far = nearest
        .last()
        .copied()
        .unwrap_or((ObserverIndex::MAX, f64::INFINITY));
    // 1) Try each newly sampled observer against the pre-repair farthest (distance + index tie-break).
    insert_sampled_observers(nearest, model, point, far, batch_new);
    // 2) Only after all inserts: remove observers that were replaced this batch.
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

fn score_from_filtered_active(model: &SdoStreamModel, point: &[f64]) -> Option<f64> {
    let m = median_active_count(model.x());
    let active = model.knn_active(point, m);
    if active.len() < m {
        return None;
    }
    Some(score_from_nearest_active(model, &active).expect("m active distances"))
}

/// Phase 5: score from repaired `nearest` when it already has `m` actives; else filtered requery.
pub fn score_point_cached(
    model: &SdoStreamModel,
    point: &[f64],
    nearest: &[(ObserverIndex, f64)],
) -> f64 {
    let x = model.x();
    let m = median_active_count(x);
    let count_active = count_active_in_nearest(model, nearest, m);

    let refreshed = if count_active < m {
        model.knn_active(point, m)
    } else {
        Vec::new()
    };
    let nearest = if count_active < m {
        refreshed.as_slice()
    } else {
        nearest
    };

    if count_active_in_nearest(model, nearest, m) >= m {
        let active = nearest_active_x(model, nearest, m);
        return score_from_nearest_active(model, &active).expect("m active distances");
    }

    score_point(model, point)
}

/// Score one point via filtered live kNN for `m` active neighbors.
pub fn score_point(model: &SdoStreamModel, point: &[f64]) -> f64 {
    if let Some(score) = score_from_filtered_active(model, point) {
        return score;
    }
    // Rare: fewer than m actives in the tree — fall back to live neighbors.
    log::warn!("fewer than m actives in the tree, falling back to live neighbors");
    let fresh = model.knn(point, oversampling_x(&model.core));
    score_from_nearest_active_or_fallback(model, &fresh, model.x())
}

/// Parallel read-only scores for a row-major batch.
pub fn predict_score_chunk(
    model: &mut SdoStreamModel,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    now: f64,
) -> Vec<f64> {
    model.ensure_active_threshold_at(now);
    let model = &*model;
    (0..n_rows)
        .into_par_iter()
        .map(|i| {
            let start = i * n_cols;
            let row = &data[start..start + n_cols];
            score_point(model, row)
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
    fn nearest_cmp_prefers_older_on_equal_distance() {
        let older = (1usize, 1.0);
        let younger = (5usize, 1.0);
        assert_eq!(nearest_cmp(&older, &younger), std::cmp::Ordering::Less);
        let mut nearest = vec![older, younger];
        nearest.sort_by(nearest_cmp);
        assert_eq!(nearest.last().copied(), Some(younger));
    }

    #[test]
    fn insert_uses_index_tiebreak_against_farthest() {
        let mut nearest = vec![(10usize, 1.0), (20usize, 2.0)];
        let far = *nearest.last().unwrap();
        // Same distance as farthest (20), but older index → closer under tie-break → insert.
        let candidate_older = (5usize, 2.0);
        assert_eq!(
            nearest_cmp(&candidate_older, &far),
            std::cmp::Ordering::Less
        );
        nearest.push(candidate_older);
        nearest.sort_by(nearest_cmp);
        assert_eq!(nearest.last().map(|e| e.0), Some(20));

        // Same distance as farthest, younger index → not closer → do not insert.
        let far = *nearest.last().unwrap();
        let candidate_younger = (30usize, 2.0);
        assert_ne!(
            nearest_cmp(&candidate_younger, &far),
            std::cmp::Ordering::Less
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
        model.ensure_active_threshold_at(0.0);

        for point in [[0.25], [1.5], [3.5], [-1.0]] {
            let scored = score_point(&model, &point);
            let m = median_active_count(model.x());
            let manual = model.knn_active(&point, m)[m - 1].1;
            assert!(
                (scored - manual).abs() < 1e-12,
                "point={point:?}: score_point={scored} vs manual={manual}"
            );
        }
    }
}
