use sdo::median_distances;

use crate::config::SdoStreamConfig;
use crate::model::SdoStreamModel;
use crate::search::active_knn_median;

/// Score one point via M-Tree kNN.
pub fn stream_score_tree(model: &SdoStreamModel, point: &[f64]) -> f64 {
    if model.is_empty() {
        return 0.0;
    }
    match active_knn_median(model, point) {
        Ok(score) => score,
        Err(_) => {
            let x = model.x();
            let mut distances: Vec<f64> = model.knn(point, x).into_iter().map(|(_, d)| d).collect();
            if distances.is_empty() {
                0.0
            } else {
                median_distances(&mut distances)
            }
        }
    }
}

/// Score one point without updating the model.
pub fn score_at_time(
    model: &SdoStreamModel,
    _config: &SdoStreamConfig,
    point: &[f64],
    _now: f64,
) -> f64 {
    stream_score_tree(model, point)
}
