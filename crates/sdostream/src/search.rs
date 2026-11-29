use rayon::prelude::*;
use sdo::ObserverIndex;

use crate::model::{seed_from_nearest, SdoStreamModel};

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
        let include = fit_only || model.is_active(ev.inserted);
        if !include {
            continue;
        }
        let Some(d) = model.distance_point_to_observer(point, ev.inserted) else {
            return false;
        };
        let kth = if nearest.len() >= x {
            nearest.get(x - 1).map(|(_, kd)| *kd)
        } else {
            None
        };
        let should_insert = nearest.len() < x || kth.map(|kd| d <= kd).unwrap_or(true);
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
    if nearest.len() < x {
        return false;
    }
    nearest.iter().all(|&(o, _)| model.has_observer(o))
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

/// Score from active neighbors in order: distance at index `m-1`.
fn score_internal(
    active: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
) -> Result<f64, sdo::SdoError> {
    let m = median_active_count(model.x());
    if active.len() < m {
        return Err(sdo::SdoError::InsufficientActiveNeighbors {
            needed: m,
            found: active.len(),
        });
    }
    Ok(active[m - 1].1)
}

/// Score with active `nearest(m)` when `>= m` actives; else farthest distance in `nearest`.
fn score_or_fallback(nearest: &[(ObserverIndex, f64)], model: &SdoStreamModel, x: usize) -> f64 {
    let m = median_active_count(x);
    let active = active(nearest, model, m);
    if active.len() >= m {
        return score_internal(&active, model).expect("m active distances");
    }

    max(nearest).unwrap_or(0.0)
}

fn query_and_score_internal(
    model: &SdoStreamModel,
    point: &[f64],
    seed: Option<ObserverIndex>,
) -> Option<f64> {
    let m = median_active_count(model.x());
    let active = model.knn_active(point, m, seed);
    if active.len() < m {
        return None;
    }
    Some(score_internal(&active, model).expect("m active distances"))
}

/// Phase 5: score from fresh `nearest` when it has `m` actives; else seeded active requery.
pub fn score(nearest: &[(ObserverIndex, f64)], model: &SdoStreamModel, point: &[f64]) -> f64 {
    let x = model.x();
    let m = median_active_count(x);
    let c = count_active(nearest, model, m);
    let seed = seed_from_nearest(nearest, |obs| model.has_observer(obs));

    let refreshed = if c < m {
        model.knn_active(point, m, seed)
    } else {
        Vec::new()
    };
    let nearest = if c < m { refreshed.as_slice() } else { nearest };

    if count_active(nearest, model, m) >= m {
        let active = active(nearest, model, m);
        return score_internal(&active, model).expect("m active distances");
    }

    query_and_score_seeded(model, point, seed)
}

/// Score one point via filtered live kNN for `m` active neighbors.
pub fn query_and_score(model: &SdoStreamModel, point: &[f64]) -> f64 {
    query_and_score_seeded(model, point, None)
}

fn query_and_score_seeded(
    model: &SdoStreamModel,
    point: &[f64],
    seed: Option<ObserverIndex>,
) -> f64 {
    if let Some(score) = query_and_score_internal(model, point, seed) {
        return score;
    }
    // Rare: fewer than m actives in the tree — fall back to live neighbors.
    log::warn!("fewer than m actives in the tree, falling back to live neighbors");
    let fresh = model.knn(point, model.x(), seed);
    score_or_fallback(&fresh, model, model.x())
}

/// Parallel read-only scores for a row-major batch.
pub fn score_chunk(
    model: &mut SdoStreamModel,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    now: f64,
) -> Vec<f64> {
    model.fit(now);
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
            let scored = query_and_score(&model, &point);
            let m = median_active_count(model.x());
            let manual = model.knn_active(&point, m, None)[m - 1].1;
            assert!(
                (scored - manual).abs() < 1e-12,
                "point={point:?}: score_point={scored} vs manual={manual}"
            );
        }
    }
}
