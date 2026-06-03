use sdo::{median_distances, ObserverIndex, SdoError};

use crate::model::SdoStreamModel;

pub use sdo::search::{active_fraction, candidate_k, candidate_k_from, median_active_count};

pub fn stream_candidate_k(model: &SdoStreamModel) -> usize {
    candidate_k_from(model.k(), model.n_active_observers(), model.x())
}

/// Score from a single kNN result (y = max(x, candidate_k) neighbors).
pub fn score_from_knn(model: &SdoStreamModel, knn: &[(ObserverIndex, f64)]) -> Result<f64, SdoError> {
    let m = median_active_count(model.x());
    let mut distances = Vec::with_capacity(m);

    for &(obs, d) in knn {
        if model.is_active(obs) {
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

/// Score from kNN, falling back to median distance over `nearest_x` neighbors.
pub fn score_from_knn_or_fallback(
    model: &SdoStreamModel,
    knn: &[(ObserverIndex, f64)],
    nearest_x: &[(ObserverIndex, f64)],
) -> f64 {
    score_from_knn(model, knn).unwrap_or_else(|_| {
        let mut distances: Vec<f64> = nearest_x.iter().map(|(_, d)| *d).collect();
        if distances.is_empty() {
            0.0
        } else {
            median_distances(&mut distances)
        }
    })
}

/// Score one point: kNN with y candidates, filter active, median of m closest active.
#[allow(dead_code)]
pub fn active_knn_median(model: &SdoStreamModel, row: &[f64]) -> Result<f64, SdoError> {
    let y = stream_candidate_k(model);
    let knn = model.knn(row, y);
    score_from_knn(model, &knn)
}
