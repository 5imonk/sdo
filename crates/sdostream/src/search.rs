use sdo::{median_distances, SdoError};

use crate::model::SdoStreamModel;

pub use sdo::search::{active_fraction, candidate_k, candidate_k_from, median_active_count};

fn stream_candidate_k(model: &SdoStreamModel) -> usize {
    candidate_k_from(model.k(), model.n_active_observers(), model.x())
}

/// Score one point: kNN with y candidates, filter active, median of m closest active.
pub fn active_knn_median(model: &SdoStreamModel, row: &[f64]) -> Result<f64, SdoError> {
    let y = stream_candidate_k(model);
    let m = median_active_count(model.x());

    let knn = model.knn(row, y);
    let mut distances = Vec::with_capacity(m);

    for (obs, d) in knn {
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
