use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use mtree::distance::EuclideanDistance;
use mtree::{MTree, Point};
use rand::seq::index::sample;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;

use crate::config::SdoConfig;
use crate::error::Result;
use crate::model::SdoModel;
use crate::observer::Observer;
use crate::score::validate_shape;

pub fn fit(data: &[f64], n_rows: usize, n_cols: usize, config: &SdoConfig) -> Result<SdoModel> {
    validate_shape(data, n_rows, n_cols)?;
    config.validate(n_rows)?;

    let mut rng = ChaCha8Rng::seed_from_u64(config.seed);
    let observer_row_indices: Vec<usize> = sample(&mut rng, n_rows, config.k).into_vec();

    let mut observers: HashMap<usize, Observer> = HashMap::with_capacity(config.k);
    for (orig_index, &row_idx) in observer_row_indices.iter().enumerate() {
        let start = row_idx * n_cols;
        let coords = data[start..start + n_cols].to_vec();
        observers.insert(orig_index, Observer::new_batch(coords, 0.0, orig_index));
    }

    let tree = build_tree(&observers);
    let counts = count_observations(&tree, data, n_rows, n_cols, config.x, config.k);

    for (orig_index, count) in counts.into_iter().enumerate() {
        if let Some(obs) = observers.get_mut(&orig_index) {
            obs.observation_count = count as f64;
        }
    }

    let sorted_by_count: Vec<usize> = {
        let mut indices: Vec<usize> = observers.keys().copied().collect();
        indices.sort_by(|&a, &b| {
            let oa = &observers[&a];
            let ob = &observers[&b];
            ob.observation_count
                .partial_cmp(&oa.observation_count)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        indices
    };

    let tree = build_tree(&observers);

    Ok(SdoModel {
        observers,
        tree,
        k: config.k,
        x: config.x,
        rho: config.rho,
        n_features: n_cols,
        next_index: config.k,
        fading: None,
        sorted_by_count: Some(sorted_by_count),
        sort_dirty: false,
    })
}

fn build_tree(observers: &HashMap<usize, Observer>) -> MTree<Point, usize> {
    let mut tree = MTree::with_distance(EuclideanDistance);
    for obs in observers.values() {
        tree.insert(Point(obs.coords.clone()), obs.orig_index);
    }
    tree
}

fn count_observations(
    tree: &MTree<Point, usize>,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    x: usize,
    k: usize,
) -> Vec<usize> {
    let counters: Vec<AtomicUsize> = (0..k).map(|_| AtomicUsize::new(0)).collect();

    (0..n_rows).into_par_iter().for_each(|i| {
        let start = i * n_cols;
        let needle = Point(data[start..start + n_cols].to_vec());
        let knn = tree.knn_search(&needle, x);
        for (node, _) in knn {
            let orig_index = node.value.1;
            counters[orig_index].fetch_add(1, Ordering::Relaxed);
        }
    });

    counters
        .into_iter()
        .map(|c| c.load(Ordering::Relaxed))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observer::observer_ge;
    use crate::score::score_samples;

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
        let config = SdoConfig {
            k: 4,
            x: 2,
            rho: 0.25,
            seed: 42,
        };
        let model = fit(&data, rows, cols, &config).unwrap();
        let scores = score_samples(&model, &data, rows, cols).unwrap();
        assert!(scores[5] > scores[0]);
        assert!(scores[5] > scores[4]);
    }

    #[test]
    fn higher_rho_marks_more_idle() {
        let (data, rows, cols) = toy_data();
        let low_rho = SdoConfig {
            k: 5,
            x: 2,
            rho: 0.1,
            seed: 7,
        };
        let high_rho = SdoConfig {
            k: 5,
            x: 2,
            rho: 0.5,
            seed: 7,
        };
        let m_low = fit(&data, rows, cols, &low_rho).unwrap();
        let m_high = fit(&data, rows, cols, &high_rho).unwrap();
        assert_eq!(m_low.len(), 5);
        assert_eq!(m_high.len(), 5);
        assert!(m_high.n_active_observers() <= m_low.n_active_observers());
    }

    #[test]
    fn observers_sorted_by_count_then_index() {
        let (data, rows, cols) = toy_data();
        let config = SdoConfig {
            k: 5,
            x: 2,
            rho: 0.1,
            seed: 1,
        };
        let model = fit(&data, rows, cols, &config).unwrap();
        assert_eq!(model.len(), model.k);
        let sorted = model.observers_sorted();
        for i in 0..sorted.len().saturating_sub(1) {
            assert!(observer_ge(sorted[i], sorted[i + 1]));
        }
        assert_eq!(model.n_active_observers(), config.n_active());
    }

    #[test]
    fn tie_break_determines_active_prefix() {
        use std::collections::HashMap;

        let mut observers: HashMap<usize, Observer> = HashMap::new();
        for (orig_index, coords) in [vec![0.0], vec![1.0], vec![2.0], vec![3.0]]
            .into_iter()
            .enumerate()
        {
            let count = if orig_index < 3 { 5.0 } else { 1.0 };
            observers.insert(orig_index, Observer::new_batch(coords, count, orig_index));
        }
        let sorted_by_count: Vec<usize> = vec![0, 1, 2, 3];
        let model = SdoModel {
            observers,
            tree: MTree::with_distance(EuclideanDistance),
            k: 4,
            x: 1,
            rho: 0.5,
            n_features: 1,
            next_index: 4,
            fading: None,
            sorted_by_count: Some(sorted_by_count),
            sort_dirty: false,
        };
        assert_eq!(model.n_active_observers(), 2);
        assert!(model.is_active(0));
        assert!(model.is_active(1));
        assert!(!model.is_active(2));
        assert!(!model.is_active(3));
    }
}
