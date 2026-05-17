use mtree::{MTree, Point};

use crate::observer::{observer_gt, SdoObserver};

/// Trained batch SDO model: observers sorted once by count (desc), then `orig_index` (asc).
pub struct SdoModel {
    pub(crate) observers: Vec<SdoObserver>,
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

    /// Index of the first idle observer in the sorted observer list.
    pub fn threshold_observer_idx(&self) -> usize {
        self.n_active_observers()
    }

    pub fn observers(&self) -> &[SdoObserver] {
        &self.observers
    }

    pub fn observers_sorted(&self) -> &[SdoObserver] {
        &self.observers
    }

    pub fn observation_counts(&self) -> Vec<f64> {
        self.observers.iter().map(|o| o.observation_count).collect()
    }

    /// First idle observer in sorted order (`None` if all are active).
    pub fn threshold_observer(&self) -> Option<&SdoObserver> {
        if self.k_idle() == 0 {
            return None;
        }
        self.observers.get(self.threshold_observer_idx())
    }

    /// Active iff strictly greater than the threshold observer in sort order.
    pub fn is_active(&self, orig_index: usize) -> bool {
        match self.threshold_observer() {
            None => true,
            Some(threshold) => self
                .observers
                .iter()
                .find(|o| o.orig_index == orig_index)
                .is_some_and(|obs| observer_gt(obs, threshold)),
        }
    }
}
