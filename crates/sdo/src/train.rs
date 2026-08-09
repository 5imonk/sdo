use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use mtree::Point;
use rand::seq::index::sample;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;

use crate::config::SdoConfig;
use crate::error::Result;
use crate::model::{ObserverIndex, SdoModel};
use crate::score::validate_shape;

pub fn fit(data: &[f64], n_rows: usize, n_cols: usize, config: &SdoConfig) -> Result<SdoModel> {
    validate_shape(data, n_rows, n_cols)?;
    config.validate(n_rows)?;
    config.validate_n_features(n_cols)?;

    let mut rng = ChaCha8Rng::seed_from_u64(config.seed);
    let observer_row_indices: Vec<usize> = sample(&mut rng, n_rows, config.k).into_vec();

    let mut model = SdoModel::new(config);

    for &row_idx in &observer_row_indices {
        let start = row_idx * n_cols;
        let coords = data[start..start + n_cols].to_vec();
        model
            .insert_observer(coords, 0.0)
            .map_err(|_| crate::error::SdoError::DuplicateKey)?;
    }

    let counters: HashMap<ObserverIndex, AtomicUsize> = model
        .observer_indices()
        .iter()
        .map(|&obs| (obs, AtomicUsize::new(0)))
        .collect();

    let tree = &model.live.tree;
    let observer_by_entry = &model.live.observer_by_entry;

    (0..n_rows).into_par_iter().for_each(|i| {
        let start = i * n_cols;
        let needle = Point(data[start..start + n_cols].to_vec());
        let knn = tree.knn_search(&needle, config.x);
        for (node, _) in knn {
            if let Some(&obs) = observer_by_entry.get(&node.id) {
                if let Some(counter) = counters.get(&obs) {
                    counter.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    });

    let final_counts: Vec<(ObserverIndex, f64)> = model
        .live
        .tree
        .iter()
        .filter_map(|node| {
            let obs = model.live.observer_by_entry.get(&node.id).copied()?;
            let c = counters.get(&obs)?.load(Ordering::Relaxed) as f64;
            Some((obs, c))
        })
        .collect();
    for (obs, c) in final_counts {
        model.set_count(obs, c);
    }

    #[cfg(test)]
    model.assert_maps_consistent();

    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observer::observer_ge;

    fn toy_data() -> (Vec<f64>, usize, usize) {
        let data = vec![
            0.0, 0.0, //
            0.1, 0.0, //
            0.0, 0.1, //
            0.1, 0.1, //
            0.05, 0.05, //
            10.0, 10.0, //
        ];
        (data, 6, 2)
    }

    #[test]
    fn fit_scores_outlier_higher() {
        let (data, rows, cols) = toy_data();
        let config = SdoConfig::new(4, 2, 0.25, cols, 42);
        let mut model = fit(&data, rows, cols, &config).unwrap();
        let scores = crate::score::score_samples(&mut model, &data, rows, cols).unwrap();
        assert!(scores[5] > scores[0]);
        assert!(scores[5] > scores[4]);
    }

    #[test]
    fn higher_rho_marks_more_idle() {
        let (data, rows, cols) = toy_data();
        let low_rho = SdoConfig::new(5, 2, 0.1, cols, 7);
        let high_rho = SdoConfig::new(5, 2, 0.5, cols, 7);
        let m_low = fit(&data, rows, cols, &low_rho).unwrap();
        let m_high = fit(&data, rows, cols, &high_rho).unwrap();
        assert_eq!(m_low.n_observers(), 5);
        assert_eq!(m_high.n_observers(), 5);
        assert!(m_high.n_active_observers() <= m_low.n_active_observers());
    }

    #[test]
    fn observers_sorted_by_count_then_index() {
        let (data, rows, cols) = toy_data();
        let config = SdoConfig::new(5, 2, 0.1, cols, 1);
        let model = fit(&data, rows, cols, &config).unwrap();
        let indices = model.observers_sorted();
        assert_eq!(indices.len(), model.k);
        for i in 0..indices.len().saturating_sub(1) {
            let a = indices[i];
            let b = indices[i + 1];
            assert!(observer_ge(
                model.count(a).unwrap(),
                a,
                model.count(b).unwrap(),
                b
            ));
        }
        assert_eq!(model.n_active_observers(), config.n_active());
    }

    #[test]
    fn tie_break_determines_active_prefix() {
        let mut model = SdoModel::new(&SdoConfig::new(4, 1, 0.5, 1, 0));
        let h0 = model.insert_observer(vec![0.0], 5.0).unwrap();
        let h1 = model.insert_observer(vec![1.0], 5.0).unwrap();
        let h2 = model.insert_observer(vec![2.0], 5.0).unwrap();
        let _h3 = model.insert_observer(vec![3.0], 1.0).unwrap();
        assert_eq!(model.n_active_observers(), 2);
        assert!(model.is_active(h0.observer_index));
        assert!(model.is_active(h1.observer_index));
        assert!(!model.is_active(h2.observer_index));
    }

    #[test]
    fn ensure_active_threshold_caches_until_mutation() {
        let mut model = SdoModel::new(&SdoConfig::new(4, 1, 0.5, 1, 0));
        let h0 = model.insert_observer(vec![0.0], 5.0).unwrap();
        let _h1 = model.insert_observer(vec![1.0], 5.0).unwrap();
        let _h2 = model.insert_observer(vec![2.0], 5.0).unwrap();
        let _h3 = model.insert_observer(vec![3.0], 1.0).unwrap();
        assert!(!model.threshold_cache_is_some());
        model.ensure_active_threshold();
        assert!(model.threshold_cache_is_some());
        let _ = model.is_active(h0.observer_index);
        assert!(model.threshold_cache_is_some());
        model.set_count(h0.observer_index, 10.0);
        assert!(!model.threshold_cache_is_some());
    }

    #[test]
    fn active_tree_membership_matches_is_active() {
        let config = SdoConfig::new(4, 1, 0.5, 1, 0).with_maintain_active_tree(true);
        let mut model = SdoModel::new(&config);
        let h0 = model.insert_observer(vec![0.0], 5.0).unwrap();
        let h1 = model.insert_observer(vec![1.0], 5.0).unwrap();
        let h2 = model.insert_observer(vec![2.0], 5.0).unwrap();
        let h3 = model.insert_observer(vec![3.0], 1.0).unwrap();
        assert!(model.maintain_active_tree());
        assert_eq!(model.active_tree_is_dirty(), Some(true));
        model.ensure_active_threshold();
        assert_eq!(model.active_tree_is_dirty(), Some(false));
        assert_eq!(model.n_active_tree_observers(), Some(2));
        assert!(model.is_active(h0.observer_index));
        assert!(model.is_active(h1.observer_index));
        assert!(!model.is_active(h2.observer_index));
        assert!(!model.is_active(h3.observer_index));
        model.assert_maps_consistent();
    }

    #[test]
    fn active_tree_rebuilds_after_count_mutation() {
        let config = SdoConfig::new(4, 1, 0.5, 1, 0).with_maintain_active_tree(true);
        let mut model = SdoModel::new(&config);
        let h0 = model.insert_observer(vec![0.0], 5.0).unwrap();
        let h1 = model.insert_observer(vec![1.0], 4.0).unwrap();
        let h2 = model.insert_observer(vec![2.0], 3.0).unwrap();
        let _h3 = model.insert_observer(vec![3.0], 1.0).unwrap();
        model.ensure_active_threshold();
        assert_eq!(model.n_active_tree_observers(), Some(2));
        assert!(model.is_active(h0.observer_index));
        assert!(model.is_active(h1.observer_index));
        assert!(!model.is_active(h2.observer_index));

        // Promote h2 above h1 by count.
        model.set_count(h2.observer_index, 10.0);
        assert_eq!(model.active_tree_is_dirty(), Some(true));
        model.ensure_active_threshold();
        assert_eq!(model.active_tree_is_dirty(), Some(false));
        assert!(model.is_active(h2.observer_index));
        assert!(model.is_active(h0.observer_index));
        assert!(!model.is_active(h1.observer_index));
        assert_eq!(model.n_active_tree_observers(), Some(2));
        model.assert_maps_consistent();
    }
}
