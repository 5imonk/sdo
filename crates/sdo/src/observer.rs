/// One SDO observer with observation count, stable tie-break id, and optional stream times.
#[derive(Debug, Clone)]
pub struct Observer {
    pub coords: Vec<f64>,
    pub observation_count: f64,
    pub orig_index: usize,
    pub time_touched: f64,
    pub time_added: f64,
}

impl Observer {
    pub fn new_batch(coords: Vec<f64>, observation_count: f64, orig_index: usize) -> Self {
        Self {
            coords,
            observation_count,
            orig_index,
            time_touched: 0.0,
            time_added: 0.0,
        }
    }

    pub fn new_stream(coords: Vec<f64>, now: f64, orig_index: usize) -> Self {
        Self {
            coords,
            observation_count: 1.0,
            orig_index,
            time_touched: now,
            time_added: now,
        }
    }

    /// Faded observation count at `common_touched`.
    pub fn faded_observations(&self, fading: f64, _now: f64, common_touched: f64) -> f64 {
        self.observation_count * fading.powf(common_touched - self.time_touched)
    }

    /// Age term `1 - f^(now - time_added)` for average-quality comparison.
    pub fn age_factor(&self, fading: f64, now: f64) -> f64 {
        1.0 - fading.powf(now - self.time_added)
    }

    /// Average observation quality (dSalmon `getAvObservations`).
    pub fn avg_observations(&self, fading: f64, now: f64) -> f64 {
        let age = self.age_factor(fading, now);
        if age <= 0.0 {
            return self.observation_count;
        }
        (1.0 - fading) * self.observation_count * fading.powf(now - self.time_touched) / age
    }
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

/// Sort key: higher faded `P` first, then lower `orig_index` (dSalmon `ObserverCompare`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FadedSortKey {
    pub faded_p: f64,
    pub orig_index: usize,
}

impl Eq for FadedSortKey {}

impl PartialOrd for FadedSortKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FadedSortKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.faded_p
            .partial_cmp(&other.faded_p)
            .unwrap_or(std::cmp::Ordering::Equal)
            .reverse()
            .then_with(|| self.orig_index.cmp(&other.orig_index))
    }
}

/// Returns true if `a` is worse than `b` for replacement (dSalmon `ObserverAvCompare`).
pub fn observer_is_worse(a: &Observer, b: &Observer, fading: f64, now: f64) -> bool {
    let common = a.time_touched.max(b.time_touched).max(now);
    let obs_a = a.faded_observations(fading, now, common);
    let obs_b = b.faded_observations(fading, now, common);
    let age_a = a.age_factor(fading, now);
    let age_b = b.age_factor(fading, now);
    obs_a * age_b < obs_b * age_a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faded_observations_decay_with_time() {
        let fading = 0.99;
        let obs = Observer {
            coords: vec![0.0],
            observation_count: 10.0,
            orig_index: 0,
            time_touched: 0.0,
            time_added: 0.0,
        };
        let at_10 = obs.faded_observations(fading, 10.0, 10.0);
        let at_20 = obs.faded_observations(fading, 20.0, 20.0);
        assert!(at_20 < at_10);
    }
}
