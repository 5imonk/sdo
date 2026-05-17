/// One streaming observer (dSalmon `SDOstream::Observer`).
#[derive(Debug, Clone)]
pub struct StreamObserver {
    pub coords: Vec<f64>,
    pub observations: f64,
    pub time_touched: f64,
    pub time_added: f64,
    pub index: usize,
}

impl StreamObserver {
    pub fn new(coords: Vec<f64>, observations: f64, now: f64, index: usize) -> Self {
        Self {
            coords,
            observations,
            time_touched: now,
            time_added: now,
            index,
        }
    }

    /// Faded observation count at `common_touched`.
    pub fn faded_observations(&self, fading: f64, _now: f64, common_touched: f64) -> f64 {
        self.observations * fading.powf(common_touched - self.time_touched)
    }

    /// Age term `1 - f^(now - time_added)` for average-quality comparison.
    pub fn age_factor(&self, fading: f64, now: f64) -> f64 {
        1.0 - fading.powf(now - self.time_added)
    }

    /// Average observation quality (dSalmon `getAvObservations`).
    pub fn avg_observations(&self, fading: f64, now: f64) -> f64 {
        let age = self.age_factor(fading, now);
        if age <= 0.0 {
            return self.observations;
        }
        (1.0 - fading) * self.observations * fading.powf(now - self.time_touched) / age
    }
}

/// Sort key: higher faded `P` first, then lower `index` (dSalmon `ObserverCompare`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FadedSortKey {
    pub faded_p: f64,
    pub index: usize,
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
            .then_with(|| self.index.cmp(&other.index))
    }
}

/// Returns true if `a` is worse than `b` for replacement (dSalmon `ObserverAvCompare`).
pub fn observer_is_worse(a: &StreamObserver, b: &StreamObserver, fading: f64, now: f64) -> bool {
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
        let obs = StreamObserver {
            coords: vec![0.0],
            observations: 10.0,
            time_touched: 0.0,
            time_added: 0.0,
            index: 0,
        };
        let at_10 = obs.faded_observations(fading, 10.0, 10.0);
        let at_20 = obs.faded_observations(fading, 20.0, 20.0);
        assert!(at_20 < at_10);
    }
}
