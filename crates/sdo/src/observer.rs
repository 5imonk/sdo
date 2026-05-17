/// One batch SDO observer: coordinates, observation count, stable tie-break id.
#[derive(Debug, Clone)]
pub struct SdoObserver {
    pub coords: Vec<f64>,
    pub observation_count: f64,
    pub orig_index: usize,
}

impl SdoObserver {
    pub fn new(coords: Vec<f64>, observation_count: f64, orig_index: usize) -> Self {
        Self {
            coords,
            observation_count,
            orig_index,
        }
    }
}

/// Sort order: higher count first; tie-break by smaller `orig_index`.
pub fn observer_ge(a: &SdoObserver, b: &SdoObserver) -> bool {
    a.observation_count > b.observation_count
        || (a.observation_count == b.observation_count && a.orig_index <= b.orig_index)
}

/// Strictly before `b` in sort order (active vs. first idle threshold).
pub fn observer_gt(a: &SdoObserver, b: &SdoObserver) -> bool {
    a.observation_count > b.observation_count
        || (a.observation_count == b.observation_count && a.orig_index < b.orig_index)
}
