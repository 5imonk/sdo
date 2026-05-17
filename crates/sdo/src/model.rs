use std::collections::HashMap;

use mtree::distance::EuclideanDistance;
use mtree::{MTree, Point};

use crate::observer::{observer_gt, observer_is_worse, FadedSortKey, Observer};

/// Trained or streaming SDO model: observers in a map + M-Tree keyed by `orig_index`.
pub struct SdoModel {
    pub(crate) observers: HashMap<usize, Observer>,
    pub(crate) tree: MTree<Point, usize>,
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub n_features: usize,
    pub(crate) next_index: usize,
    pub(crate) fading: Option<f64>,
    /// Batch: cached `orig_index` order (count desc, index asc); invalidated on count change.
    pub(crate) sorted_by_count: Option<Vec<usize>>,
    pub(crate) sort_dirty: bool,
}

impl SdoModel {
    pub fn stream_empty(
        k: usize,
        x: usize,
        rho: f64,
        n_features: usize,
        fading: f64,
    ) -> Self {
        Self {
            observers: HashMap::new(),
            tree: MTree::with_distance(EuclideanDistance),
            k,
            x,
            rho,
            n_features,
            next_index: 0,
            fading: Some(fading),
            sorted_by_count: None,
            sort_dirty: false,
        }
    }

    pub fn n_features(&self) -> usize {
        self.n_features
    }

    pub fn is_streaming(&self) -> bool {
        self.fading.is_some()
    }

    pub fn fading(&self) -> Option<f64> {
        self.fading
    }

    pub fn len(&self) -> usize {
        self.observers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.observers.is_empty()
    }

    pub fn n_observers(&self) -> usize {
        if self.is_streaming() {
            self.observers.len()
        } else {
            self.k
        }
    }

    fn size_basis(&self) -> usize {
        if self.is_streaming() {
            self.observers.len().max(1)
        } else {
            self.k
        }
    }

    pub fn k_idle(&self) -> usize {
        self.k_idle_at(self.size_basis())
    }

    pub fn k_idle_at(&self, n: usize) -> usize {
        (self.rho * n as f64).floor() as usize
    }

    pub fn n_active_observers(&self) -> usize {
        self.n_active_observers_at(self.size_basis())
    }

    pub fn n_active_observers_at(&self, n: usize) -> usize {
        n.saturating_sub(self.k_idle_at(n))
    }

    /// Position of the first idle observer in count-sorted order.
    pub fn threshold_observer_idx(&self) -> usize {
        self.n_active_observers()
    }

    pub fn get(&self, orig_index: usize) -> Option<&Observer> {
        self.observers.get(&orig_index)
    }

    pub fn alloc_index(&mut self) -> usize {
        let idx = self.next_index;
        self.next_index += 1;
        idx
    }

    fn invalidate_sort_cache(&mut self) {
        self.sort_dirty = true;
    }

    /// `orig_index` list sorted by observation count (desc), then `orig_index` (asc).
    pub fn indices_sorted_by_count(&mut self) -> Vec<usize> {
        if !self.sort_dirty {
            if let Some(ref cached) = self.sorted_by_count {
                return cached.clone();
            }
        }
        let mut indices: Vec<usize> = self.observers.keys().copied().collect();
        indices.sort_by(|&a, &b| {
            let oa = &self.observers[&a];
            let ob = &self.observers[&b];
            ob.observation_count
                .partial_cmp(&oa.observation_count)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        if !self.is_streaming() {
            self.sorted_by_count = Some(indices.clone());
            self.sort_dirty = false;
        }
        indices
    }

    pub fn indices_sorted_by_count_readonly(&self) -> Vec<usize> {
        if !self.sort_dirty {
            if let Some(ref cached) = self.sorted_by_count {
                return cached.clone();
            }
        }
        let mut indices: Vec<usize> = self.observers.keys().copied().collect();
        indices.sort_by(|&a, &b| {
            let oa = &self.observers[&a];
            let ob = &self.observers[&b];
            ob.observation_count
                .partial_cmp(&oa.observation_count)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        indices
    }

    fn max_time_touched(&self, now: f64) -> f64 {
        self.observers
            .values()
            .map(|o| o.time_touched)
            .fold(now, f64::max)
    }

    /// Stream: sort by faded observation count at `now`.
    pub fn indices_sorted_faded(&self, now: f64) -> Vec<usize> {
        let fading = self.fading.expect("streaming model has fading");
        let common = self.max_time_touched(now);
        let mut keys: Vec<FadedSortKey> = self
            .observers
            .values()
            .map(|o| FadedSortKey {
                faded_p: o.faded_observations(fading, now, common),
                orig_index: o.orig_index,
            })
            .collect();
        keys.sort();
        keys.into_iter().map(|k| k.orig_index).collect()
    }

    /// First idle observer in count-sorted order (`None` if all active).
    pub fn threshold_observer(&self) -> Option<&Observer> {
        let n = self.size_basis();
        if self.k_idle_at(n) == 0 {
            return None;
        }
        let sorted = self.indices_sorted_by_count_readonly();
        let pos = self.n_active_observers_at(n);
        sorted.get(pos).and_then(|&idx| self.observers.get(&idx))
    }

    pub fn observer_at_sorted(&self, pos: usize) -> Option<&Observer> {
        self.indices_sorted_by_count_readonly()
            .get(pos)
            .and_then(|&idx| self.observers.get(&idx))
    }

    pub fn observers_sorted(&self) -> Vec<&Observer> {
        self.indices_sorted_by_count_readonly()
            .iter()
            .filter_map(|&idx| self.observers.get(&idx))
            .collect()
    }

    pub fn observation_counts(&self) -> Vec<f64> {
        self.indices_sorted_by_count_readonly()
            .iter()
            .map(|&idx| self.observers[&idx].observation_count)
            .collect()
    }

    /// Active iff strictly greater than the threshold observer in sort order.
    pub fn is_active(&self, orig_index: usize) -> bool {
        match self.threshold_observer() {
            None => true,
            Some(threshold) => self
                .observers
                .get(&orig_index)
                .is_some_and(|obs| observer_gt(obs, threshold)),
        }
    }

    pub fn knn(&self, point: &[f64], k: usize) -> Vec<(usize, f64)> {
        if self.tree.size() == 0 {
            return Vec::new();
        }
        let needle = Point(point.to_vec());
        let k = k.min(self.tree.size());
        self.tree
            .knn_search(&needle, k)
            .into_iter()
            .map(|(node, d)| (node.value.1, d))
            .collect()
    }

    pub fn observations_sum(&self, now: f64) -> f64 {
        let fading = self.fading.expect("streaming model has fading");
        self.observers
            .values()
            .map(|o| o.observation_count * fading.powf(now - o.time_touched))
            .sum()
    }

    pub fn worst_index(&self, now: f64) -> Option<usize> {
        let fading = self.fading?;
        let sorted = self.indices_sorted_faded(now);
        let first = *sorted.first()?;
        let mut worst = first;
        for &idx in sorted.iter().skip(1) {
            let w = self.observers.get(&worst).unwrap();
            let o = self.observers.get(&idx).unwrap();
            if observer_is_worse(o, w, fading, now) {
                worst = idx;
            }
        }
        Some(worst)
    }

    pub fn insert(&mut self, coords: Vec<f64>, now: f64, orig_index: usize) {
        let obs = Observer::new_stream(coords.clone(), now, orig_index);
        self.tree.insert(Point(coords), orig_index);
        self.observers.insert(orig_index, obs);
        self.invalidate_sort_cache();
    }

    pub fn replace(&mut self, worst_index: usize, coords: Vec<f64>, now: f64, new_index: usize) {
        if let Some(old) = self.observers.remove(&worst_index) {
            self.tree.erase(&Point(old.coords));
        }
        self.insert(coords, now, new_index);
    }

    /// Fade, increment observation count, and touch time for nearest observers.
    pub fn update_nearest(&mut self, nearest: &[(usize, f64)], now: f64) -> f64 {
        let fading = self.fading.expect("streaming model has fading");
        let mut nearest_sum = 0.0;
        for &(index, _) in nearest {
            if let Some(obs) = self.observers.get_mut(&index) {
                obs.observation_count *= fading.powf(now - obs.time_touched);
                obs.observation_count += 1.0;
                obs.time_touched = now;
                nearest_sum += obs.observation_count;
                self.invalidate_sort_cache();
            }
        }
        nearest_sum
    }

    pub fn rebuild_tree(&mut self) {
        self.tree = MTree::with_distance(EuclideanDistance);
        for obs in self.observers.values() {
            self.tree
                .insert(Point(obs.coords.clone()), obs.orig_index);
        }
    }
}
