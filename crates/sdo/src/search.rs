use crate::error::{Result, SdoError};
use crate::model::SdoModel;

/// Active observer fraction q = n_active / k.
pub fn active_fraction(model: &SdoModel) -> f64 {
    if model.k == 0 {
        return 0.0;
    }
    model.n_active_observers() as f64 / model.k as f64
}

/// Number of nearest candidates to request: y = ceil(x / q) + 2.
/// When there are no idle slots (`k_active >= k`), returns `x` (no oversampling).
pub fn candidate_k(model: &SdoModel) -> usize {
    candidate_k_from(model.k, model.n_active_observers(), model.x)
}

/// Compute y from k, k_active, and x (q = k_active / k).
///
/// If every live observer is active (`k_active >= k`), returns `x`.
pub fn candidate_k_from(k: usize, k_active: usize, x: usize) -> usize {
    if k == 0 {
        return x;
    }
    if k_active >= k {
        return x;
    }
    let q = k_active as f64 / k as f64;
    if q <= 0.0 {
        return x + 2;
    }
    let y = (x as f64 / q).ceil() as usize + 2;
    y.min(k).max(x)
}

/// Score uses the m-th nearest active distance, m = ceil(x / 2).
pub fn median_active_count(x: usize) -> usize {
    (x + 1) / 2
}

/// Score one point: kNN with y candidates, filter active, take m-th closest active distance.
///
/// When [`SdoModel::maintain_active_tree`] is enabled (after `ensure_active_threshold`),
/// queries exactly `m` neighbors from the active M-Tree.
///
/// Without the active tree: try `candidate_k` first; if fewer than `m` actives are found,
/// retry with a full live-tree kNN before erroring.
pub fn score_row(model: &SdoModel, row: &[f64]) -> Result<f64> {
    let m = median_active_count(model.x);

    let distances: Vec<f64> = if model.maintain_active_tree() {
        model
            .knn_active(row, m)
            .into_iter()
            .map(|(_, d)| d)
            .collect()
    } else {
        let y = candidate_k(model);
        let mut distances = active_distances_from_knn(model, row, y, m);
        if distances.len() < m {
            let n_live = model.n_observers();
            if n_live > y {
                distances = active_distances_from_knn(model, row, n_live, m);
            }
        }
        distances
    };

    if distances.len() < m {
        return Err(SdoError::InsufficientActiveNeighbors {
            needed: m,
            found: distances.len(),
        });
    }

    Ok(distances[m - 1])
}

fn active_distances_from_knn(model: &SdoModel, row: &[f64], y: usize, m: usize) -> Vec<f64> {
    let mut distances = Vec::with_capacity(m);
    for (obs, d) in model.knn(row, y) {
        if model.is_active(obs) {
            distances.push(d);
            if distances.len() == m {
                break;
            }
        }
    }
    distances
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SdoConfig;

    #[test]
    fn candidate_k_example() {
        assert_eq!(candidate_k_from(100, 70, 5), 10);
        assert_eq!(candidate_k_from(100, 100, 5), 5);
        assert_eq!(candidate_k_from(10, 10, 3), 3);
        assert_eq!(candidate_k_from(0, 0, 3), 3);
    }

    #[test]
    fn median_active_count_values() {
        assert_eq!(median_active_count(5), 3);
        assert_eq!(median_active_count(4), 2);
        assert_eq!(median_active_count(3), 2);
    }

    fn twin_models_with_idle() -> (SdoModel, SdoModel) {
        // k=5, x=3, rho=0.4 → k_idle=2, n_active=3, candidate_k=5=k > x
        let base = SdoConfig::new(5, 3, 0.4, 1, 0);
        let mut off = SdoModel::new(&base);
        let mut on = SdoModel::new(&base.clone().with_maintain_active_tree(true));
        for (coords, count) in [
            (vec![0.0], 10.0),
            (vec![1.0], 9.0),
            (vec![2.0], 8.0),
            (vec![3.0], 1.0),
            (vec![4.0], 0.5),
        ] {
            off.insert_observer(coords.clone(), count).unwrap();
            on.insert_observer(coords, count).unwrap();
        }
        off.ensure_active_threshold();
        on.ensure_active_threshold();
        (off, on)
    }

    #[test]
    fn active_knn_median_parity_with_idle_observers() {
        let (off, on) = twin_models_with_idle();
        assert!(off.k_idle() >= 1);
        assert!(off.n_active_observers() < off.k);
        assert!(candidate_k(&off) > off.x);
        assert_eq!(candidate_k(&off), off.k);

        for row in [[0.25], [1.5], [3.5], [-1.0]] {
            let a = score_row(&off, &row).unwrap();
            let b = score_row(&on, &row).unwrap();
            assert!(
                (a - b).abs() < 1e-12,
                "row={row:?}: live_fallback={a} vs active_tree={b}"
            );
        }
    }

    #[test]
    fn knn_active_matches_filtered_live_knn() {
        let config = SdoConfig::new(5, 3, 0.4, 1, 0).with_maintain_active_tree(true);
        let mut model = SdoModel::new(&config);
        for (coords, count) in [
            (vec![0.0], 10.0),
            (vec![1.0], 9.0),
            (vec![2.0], 8.0),
            (vec![3.0], 1.0),
            (vec![4.0], 0.5),
        ] {
            model.insert_observer(coords, count).unwrap();
        }
        model.ensure_active_threshold();
        let m = median_active_count(model.x);
        let point = [0.25];
        let from_active = model.knn_active(&point, m);
        let from_live: Vec<_> = model
            .knn(&point, model.n_observers())
            .into_iter()
            .filter(|&(obs, _)| model.is_active(obs))
            .take(m)
            .collect();
        assert_eq!(from_active.len(), m);
        assert_eq!(from_active, from_live);
    }
}
