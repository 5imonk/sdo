/// Sentinel cluster label before real graph/DFS assignment is wired.
pub const UNASSIGNED_LABEL: i64 = -1;

/// Public per-step result: outlier score, whether an observer was replaced, and cluster label.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClustStepOutcome {
    pub score: f64,
    pub sampled: bool,
    pub label: i64,
}
