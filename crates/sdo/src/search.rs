use crate::error::{Result, SdoError};
use crate::model::SdoModel;

/// Active observer fraction q = n_active / k.
pub fn active_fraction(model: &SdoModel) -> f64 {
    if model.k == 0 {
        return 0.0;
    }
    model.n_active_observers() as f64 / model.k as f64
}

/// Number of nearest candidates to request for fit / plain live kNN.
///
/// Currently always returns `x`. Filtered active kNN no longer needs oversampling.
///
/// TODO: Oversampling Strategie wieder einführen, falls filtered kNN nicht reicht.
pub fn oversampling_x(model: &SdoModel) -> usize {
    model.x
}

/// Score uses the m-th nearest active distance, m = ceil(x / 2).
pub fn median_active_count(x: usize) -> usize {
    (x + 1) / 2
}

/// Score one point: filtered live kNN for `m` active neighbors, take m-th distance.
pub fn score_row(model: &SdoModel, row: &[f64]) -> Result<f64> {
    let m = median_active_count(model.x);
    let distances: Vec<f64> = model
        .knn_active(row, m)
        .into_iter()
        .map(|(_, d)| d)
        .collect();

    if distances.len() < m {
        return Err(SdoError::InsufficientActiveNeighbors {
            needed: m,
            found: distances.len(),
        });
    }

    Ok(distances[m - 1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SdoConfig;

    #[test]
    fn median_active_count_values() {
        assert_eq!(median_active_count(5), 3);
        assert_eq!(median_active_count(4), 2);
        assert_eq!(median_active_count(3), 2);
    }

    fn model_with_idle() -> SdoModel {
        // k=5, x=3, rho=0.4 → k_idle=2, n_active=3
        let config = SdoConfig::new(5, 3, 0.4, 1, 0);
        let mut model = SdoModel::new(&config);
        for (i, (coords, count)) in [
            (vec![0.0], 10.0),
            (vec![1.0], 9.0),
            (vec![2.0], 8.0),
            (vec![3.0], 1.0),
            (vec![4.0], 0.5),
        ]
        .into_iter()
        .enumerate()
        {
            model.insert_observer(coords, count, &i).unwrap();
        }
        model.fit();
        model
    }

    #[test]
    fn knn_active_matches_filtered_live_knn() {
        let model = model_with_idle();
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

    #[test]
    fn knn_active_from_observer_matches_point_knn_without_self() {
        let model = model_with_idle();
        let m = median_active_count(model.x);
        let obs = model.observer_indices()[0];
        let coords = model.coords(obs).unwrap();
        let from_entry = model
            .knn_active_from_observer(obs, m, false)
            .expect("observer in tree");
        let from_point: Vec<_> = model
            .knn_active(&coords, m + 1)
            .into_iter()
            .filter(|&(idx, _)| idx != obs)
            .take(m)
            .collect();
        let from_entry_idx: Vec<_> = from_entry.iter().map(|&(idx, _)| idx).collect();
        let from_point_idx: Vec<_> = from_point.iter().map(|&(idx, _)| idx).collect();
        assert_eq!(from_entry_idx, from_point_idx);
        for (a, b) in from_entry.iter().zip(from_point.iter()) {
            assert!((a.1 - b.1).abs() <= mtree::EPSILON_MAX);
        }
        assert!(!from_entry.iter().any(|&(idx, _)| idx == obs));
    }

    #[test]
    fn knn_filtered_include_inactive_keeps_idle_inside_radius() {
        let config = SdoConfig::new(4, 2, 0.25, 1, 0);
        let mut model = SdoModel::new(&config);
        for (i, (coords, count)) in [
            (vec![0.0], 10.0),
            (vec![0.5], 1.0),
            (vec![1.0], 9.0),
            (vec![2.0], 8.0),
        ]
        .into_iter()
        .enumerate()
        {
            model.insert_observer(coords, count, &i).unwrap();
        }
        model.fit();
        let origin = model.observer_indices()[0];
        let only_active = model
            .knn_filtered_from_observer(origin, 2, false, false, |obs| model.is_active(obs))
            .unwrap();
        let mixed = model
            .knn_filtered_from_observer(origin, 2, false, true, |obs| model.is_active(obs))
            .unwrap();
        assert_eq!(only_active.len(), 2);
        assert!(mixed.len() > only_active.len());
        let idle = model.observer_indices()[1];
        assert!(!model.is_active(idle));
        assert!(mixed.iter().any(|&(obs, _)| obs == idle));
        assert!(!only_active.iter().any(|&(obs, _)| obs == idle));
    }

    #[test]
    fn neighbors_annulus_excludes_self_and_respects_band() {
        let config = SdoConfig::new(4, 2, 0.0, 1, 0);
        let mut model = SdoModel::new(&config);
        for (i, coords) in [vec![0.0], vec![1.0], vec![2.0], vec![10.0]]
            .into_iter()
            .enumerate()
        {
            model.insert_observer(coords, 1.0, &i).unwrap();
        }
        let origin = model.observer_indices()[0];
        let at2 = model.observer_indices()[2];
        let far = model.observer_indices()[3];
        let ball = model
            .neighbors_annulus_from_observer(origin, None, 2.5)
            .unwrap();
        assert!(!ball.iter().any(|&(obs, _)| obs == origin));
        assert!(ball.iter().any(|&(obs, _)| obs == at2), "ball={ball:?}");
        assert!(!ball.iter().any(|&(obs, _)| obs == far));

        let band = model
            .neighbors_annulus_from_observer(origin, Some(1.0), 2.5)
            .unwrap();
        assert!(band.iter().all(|&(_, d)| d > 1.0 && d <= 2.5 + 1e-12));
        assert!(band.iter().any(|&(obs, _)| obs == at2));
        assert!(!band.iter().any(|&(obs, _)| obs == origin));
    }

    #[test]
    fn score_row_matches_manual_active_median() {
        let model = model_with_idle();
        for row in [[0.25], [1.5], [3.5], [-1.0]] {
            let scored = score_row(&model, &row).unwrap();
            let m = median_active_count(model.x);
            let manual = model.knn_active(&row, m)[m - 1].1;
            assert!(
                (scored - manual).abs() < 1e-12,
                "row={row:?}: score_row={scored} vs manual={manual}"
            );
        }
    }
}
