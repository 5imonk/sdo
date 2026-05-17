use mtree::{MTree, Point};

use crate::observer::{observer_gt, Observer};

/// Trained SDO model: observers sorted by observation count (desc).
pub struct SdoModel {
    pub(crate) observers: Vec<Observer>,
    pub(crate) tree: MTree<Point, usize>,
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub n_features: usize,
}

impl SdoModel {
    pub fn n_features(&self) -> usize {
        self.n_features
    }

    pub fn n_observers(&self) -> usize {
        self.k
    }

    pub fn k_idle(&self) -> usize {
        (self.rho * self.k as f64).floor() as usize
    }

    pub fn n_active_observers(&self) -> usize {
        self.k - self.k_idle()
    }

    /// Index of the first idle observer (`n_active` when `k_idle > 0`).
    pub fn threshold_observer_idx(&self) -> usize {
        self.n_active_observers()
    }

    /// First idle observer used as the activity threshold (`None` if all are active).
    pub fn threshold_observer(&self) -> Option<&Observer> {
        if self.k_idle() == 0 {
            return None;
        }
        self.observers.get(self.threshold_observer_idx())
    }

    pub fn observers(&self) -> &[Observer] {
        &self.observers
    }

    pub fn observation_counts(&self) -> Vec<f64> {
        self.observers
            .iter()
            .map(|o| o.observation_count)
            .collect()
    }

    /// Active iff strictly greater than the threshold observer in sort order.
    pub fn is_active(&self, pos: usize) -> bool {
        match self.threshold_observer() {
            None => true,
            Some(threshold) => self
                .observers
                .get(pos)
                .is_some_and(|obs| observer_gt(obs, threshold)),
        }
    }
}
