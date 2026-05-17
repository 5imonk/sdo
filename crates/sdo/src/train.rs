use std::sync::atomic::{AtomicUsize, Ordering};

use mtree::distance::EuclideanDistance;
use mtree::{MTree, Point};
use rand::seq::index::sample;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use rayon::prelude::*;

use crate::error::{Result, SdoError};
use crate::model::SdoModel;
use crate::observer::Observer;
use crate::score::validate_shape;

/// Hyperparameters for SDO training.
#[derive(Debug, Clone)]
pub struct FitConfig {
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub seed: u64,
}

pub fn fit(data: &[f64], n_rows: usize, n_cols: usize, config: &FitConfig) -> Result<SdoModel> {
    validate_shape(data, n_rows, n_cols)?;
    validate_config(config, n_rows)?;

    let k_idle = (config.rho * config.k as f64).floor() as usize;
    let n_active = config.k - k_idle;
    if n_active < config.x {
        return Err(SdoError::TooFewActiveObservers {
            kact: n_active,
            x: config.x,
        });
    }

    let mut rng = ChaCha8Rng::seed_from_u64(config.seed);
    let observer_indices: Vec<usize> = sample(&mut rng, n_rows, config.k).into_vec();

    let coords: Vec<Vec<f64>> = observer_indices
        .iter()
        .map(|&idx| {
            let start = idx * n_cols;
            data[start..start + n_cols].to_vec()
        })
        .collect();

    let tree = build_tree_from_coords(&coords);
    let counts = count_observations(&tree, data, n_rows, n_cols, config.x);
    let observers = sort_observers(coords, counts);
    let tree = build_tree(&observers);

    Ok(SdoModel {
        observers,
        tree,
        k: config.k,
        x: config.x,
        rho: config.rho,
        n_features: n_cols,
    })
}

fn validate_config(config: &FitConfig, m: usize) -> Result<()> {
    if config.k > m {
        return Err(SdoError::InvalidK { k: config.k, m });
    }
    if config.x > config.k {
        return Err(SdoError::InvalidX {
            x: config.x,
            k: config.k,
        });
    }
    if !(0.0..1.0).contains(&config.rho) {
        return Err(SdoError::InvalidRho { rho: config.rho });
    }
    Ok(())
}

fn build_tree_from_coords(coords: &[Vec<f64>]) -> MTree<Point, usize> {
    let mut tree = MTree::with_distance(EuclideanDistance);
    for (idx, key) in coords.iter().enumerate() {
        tree.insert(Point(key.clone()), idx);
    }
    tree
}

fn build_tree(observers: &[Observer]) -> MTree<Point, usize> {
    let mut tree = MTree::with_distance(EuclideanDistance);
    for (idx, obs) in observers.iter().enumerate() {
        tree.insert(Point(obs.coords.clone()), idx);
    }
    tree
}

fn count_observations(
    tree: &MTree<Point, usize>,
    data: &[f64],
    n_rows: usize,
    n_cols: usize,
    x: usize,
) -> Vec<usize> {
    let k = tree.size();
    let counters: Vec<AtomicUsize> = (0..k).map(|_| AtomicUsize::new(0)).collect();

    (0..n_rows).into_par_iter().for_each(|i| {
        let start = i * n_cols;
        let needle = Point(data[start..start + n_cols].to_vec());
        let knn = tree.knn_search(&needle, x);
        for (node, _) in knn {
            let idx = node.value.1;
            counters[idx].fetch_add(1, Ordering::Relaxed);
        }
    });

    counters
        .into_iter()
        .map(|c| c.load(Ordering::Relaxed))
        .collect()
}

fn sort_observers(coords: Vec<Vec<f64>>, counts: Vec<usize>) -> Vec<Observer> {
    let mut entries: Vec<Observer> = coords
        .into_iter()
        .enumerate()
        .map(|(orig_index, c)| Observer {
            coords: c,
            observation_count: counts[orig_index] as f64,
            orig_index,
        })
        .collect();

    entries.sort_by(|a, b| {
        b.observation_count
            .partial_cmp(&a.observation_count)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.orig_index.cmp(&b.orig_index))
    });

    entries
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
        let config = FitConfig {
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
        let low_rho = FitConfig {
            k: 5,
            x: 2,
            rho: 0.1,
            seed: 7,
        };
        let high_rho = FitConfig {
            k: 5,
            x: 2,
            rho: 0.5,
            seed: 7,
        };
        let m_low = fit(&data, rows, cols, &low_rho).unwrap();
        let m_high = fit(&data, rows, cols, &high_rho).unwrap();
        assert_eq!(m_low.observers.len(), 5);
        assert_eq!(m_high.observers.len(), 5);
        assert!(m_high.n_active_observers() <= m_low.n_active_observers());
    }

    #[test]
    fn observers_sorted_by_count_then_index() {
        let (data, rows, cols) = toy_data();
        let config = FitConfig {
            k: 5,
            x: 2,
            rho: 0.1,
            seed: 1,
        };
        let model = fit(&data, rows, cols, &config).unwrap();
        assert_eq!(model.observers.len(), model.k);
        for i in 0..model.observers.len().saturating_sub(1) {
            let a = &model.observers[i];
            let b = &model.observers[i + 1];
            assert!(observer_ge(a, b));
        }
        assert_eq!(
            model.n_active_observers(),
            model.k - (config.rho * config.k as f64).floor() as usize
        );
    }

    #[test]
    fn tie_break_determines_active_prefix() {
        let observers = sort_observers(
            vec![vec![0.0], vec![1.0], vec![2.0], vec![3.0]],
            vec![5, 5, 5, 1],
        );
        let model = SdoModel {
            observers,
            tree: MTree::with_distance(EuclideanDistance),
            k: 4,
            x: 1,
            rho: 0.5, // k_idle=2, n_active=2
            n_features: 1,
        };
        assert_eq!(model.n_active_observers(), 2);
        assert!(model.is_active(0));
        assert!(model.is_active(1));
        assert!(!model.is_active(2));
        assert!(!model.is_active(3));
    }
}
