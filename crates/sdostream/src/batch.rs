use sdo::ObserverIndex;

/// Phase 1 output: kNN neighbors (`y = max(x, candidate_k)`), no score.
#[derive(Debug, Clone)]
pub struct RowQuery {
    pub nearest: Vec<(ObserverIndex, f64)>,
}

/// Per-row result after the full pipeline.
#[derive(Debug, Clone)]
pub struct RowOutcome {
    pub score: f64,
    pub nearest: Vec<(ObserverIndex, f64)>,
    pub sampled: bool,
}

/// Phase 4 input: repaired neighbors plus row time.
#[derive(Debug, Clone)]
pub struct RowFit {
    pub time: f64,
    pub nearest: Vec<(ObserverIndex, f64)>,
}
