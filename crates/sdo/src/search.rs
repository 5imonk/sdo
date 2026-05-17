use mtree::Point;

use crate::error::{Result, SdoError};
use crate::model::SdoModel;
use crate::score::median_distances;

/// Active observer fraction q = n_active / k.
pub fn active_fraction(model: &SdoModel) -> f64 {
    if model.k == 0 {
        return 0.0;
    }
    model.n_active_observers() as f64 / model.k as f64
}

/// Number of nearest candidates to request: y = ceil(x / q) + 2.
pub fn candidate_k(model: &SdoModel) -> usize {
    candidate_k_from(model.k, model.n_active_observers(), model.x)
}

/// Compute y from k, k_active, and x (q = k_active / k).
pub fn candidate_k_from(k: usize, k_active: usize, x: usize) -> usize {
    let q = if k == 0 {
        0.0
    } else {
        k_active as f64 / k as f64
    };
    if q <= 0.0 {
        return x + 2;
    }
    let y = (x as f64 / q).ceil() as usize + 2;
    y.min(k).max(x)
}

/// Median uses m = ceil(x / 2) smallest active distances.
pub fn median_active_count(x: usize) -> usize {
    (x + 1) / 2
}

/// Score one point: kNN with y candidates, filter active, median of m closest active.
pub fn active_knn_median(model: &SdoModel, row: &[f64]) -> Result<f64> {
    let needle = Point(row.to_vec());
    let y = candidate_k(model);
    let m = median_active_count(model.x);

    let knn = model.tree.knn_search(&needle, y);
    let mut distances = Vec::with_capacity(m);

    for (node, d) in knn {
        let idx = node.value.1;
        if model.is_active(idx) {
            distances.push(d);
            if distances.len() == m {
                break;
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_k_example() {
        assert_eq!(candidate_k_from(100, 70, 5), 10);
    }

    #[test]
    fn median_active_count_values() {
        assert_eq!(median_active_count(5), 3);
        assert_eq!(median_active_count(4), 2);
        assert_eq!(median_active_count(3), 2);
    }
}
