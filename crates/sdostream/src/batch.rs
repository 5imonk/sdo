use sdo::ObserverIndex;

/// Phase 1 output per row (read-only against model snapshot).
#[derive(Debug, Clone)]
pub struct RowPredict {
    pub score: f64,
    /// kNN neighbors for fit (length ≤ x).
    pub nearest: Vec<(ObserverIndex, f64)>,
    /// Sum for sampling without mutating counts.
    pub preview_nearest_sum: f64,
    pub observations_sum: f64,
}

/// Phase 3 input: kNN from phase 1 plus row time.
#[derive(Debug, Clone)]
pub struct RowFit {
    pub time: f64,
    pub nearest: Vec<(ObserverIndex, f64)>,
}

impl RowPredict {
    #[allow(dead_code)]
    pub(crate) fn empty() -> Self {
        Self {
            score: 0.0,
            nearest: Vec::new(),
            preview_nearest_sum: 0.0,
            observations_sum: 0.0,
        }
    }
}
