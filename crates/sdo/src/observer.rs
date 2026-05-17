/// One SDO observer with training-time observation count and stable tie-break id.
#[derive(Debug, Clone)]
pub struct Observer {
    pub coords: Vec<f64>,
    pub observation_count: f64,
    pub orig_index: usize,
}

/// Sort order: higher count first; tie-break by smaller `orig_index`.
pub fn observer_ge(a: &Observer, b: &Observer) -> bool {
    a.observation_count > b.observation_count
        || (a.observation_count == b.observation_count && a.orig_index <= b.orig_index)
}

/// Strictly before `b` in sort order (active vs. first idle threshold).
pub fn observer_gt(a: &Observer, b: &Observer) -> bool {
    a.observation_count > b.observation_count
        || (a.observation_count == b.observation_count && a.orig_index < b.orig_index)
}
