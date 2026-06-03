use crate::model::SdoStreamModel;
use crate::search::{score_from_knn_or_fallback, stream_candidate_k};

/// Score one point via M-Tree kNN (read-only, no batch phases).
pub fn stream_score_tree(model: &SdoStreamModel, point: &[f64]) -> f64 {
    if model.is_empty() {
        return 0.0;
    }
    let x = model.x();
    let y = stream_candidate_k(model);
    let need = x.max(y);
    let knn = model.knn(point, need);
    let nearest: Vec<_> = knn.iter().take(x).copied().collect();
    score_from_knn_or_fallback(model, &knn, &nearest)
}
