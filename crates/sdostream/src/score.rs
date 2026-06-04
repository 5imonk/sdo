use crate::model::SdoStreamModel;
use crate::search::{score_from_nearest_or_fallback, stream_candidate_k};

/// Score one point via M-Tree kNN (read-only, no batch phases).
pub fn stream_score_tree(model: &SdoStreamModel, point: &[f64]) -> f64 {
    debug_assert!(!model.is_empty());
    let x = model.x();
    let y = stream_candidate_k(model);
    let need = x.max(y);
    let nearest = model.knn(point, need);
    score_from_nearest_or_fallback(model, &nearest, x)
}
