use std::collections::HashMap;

use mtree::distance::EuclideanDistance;
use mtree::{MTree, Point};
use sdo::{observer_gt, SdoObserver};

use crate::observer::{observer_is_worse, FadedSortKey, SDOstreamObserver};

/// Dynamic streaming SDO model: spatial index + observers with fading times.
pub struct SdoStreamModel {
    pub(crate) observers: HashMap<usize, SDOstreamObserver>,
    pub(crate) tree: MTree<Point, usize>,
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub n_features: usize,
    pub(crate) next_index: usize,
    pub(crate) fading: f64,
}

impl SdoStreamModel {
    pub fn new_empty(k: usize, x: usize, rho: f64, n_features: usize, fading: f64) -> Self {
        Self {
            observers: HashMap::new(),
            tree: MTree::with_distance(EuclideanDistance),
            k,
            x,
            rho,
            n_features,
            next_index: 0,
            fading,
        }
    }

    pub fn len(&self) -> usize {
        self.observers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.observers.is_empty()
    }

    pub fn fading(&self) -> f64 {
        self.fading
    }

    pub fn alloc_index(&mut self) -> usize {
        let idx = self.next_index;
        self.next_index += 1;
        idx
    }

    pub fn get(&self, orig_index: usize) -> Option<&SDOstreamObserver> {
        self.observers.get(&orig_index)
    }

    fn size_basis(&self) -> usize {
        self.observers.len().max(1)
    }

    pub fn k_idle(&self) -> usize {
        (self.rho * self.size_basis() as f64).floor() as usize
    }

    pub fn n_active_observers(&self) -> usize {
        self.size_basis().saturating_sub(self.k_idle())
    }

    fn indices_sorted_by_count(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = self.observers.keys().copied().collect();
        indices.sort_by(|&a, &b| {
            let oa = &self.observers[&a].core;
            let ob = &self.observers[&b].core;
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

    pub fn indices_sorted_faded(&self, now: f64) -> Vec<usize> {
        let common = self.max_time_touched(now);
        let mut keys: Vec<FadedSortKey> = self
            .observers
            .values()
            .map(|o| FadedSortKey {
                faded_p: o.faded_observations(self.fading, now, common),
                orig_index: o.orig_index(),
            })
            .collect();
        keys.sort();
        keys.into_iter().map(|k| k.orig_index).collect()
    }

    fn threshold_observer_core(&self) -> Option<&SdoObserver> {
        if self.k_idle() == 0 {
            return None;
        }
        let sorted = self.indices_sorted_by_count();
        let pos = self.n_active_observers();
        sorted
            .get(pos)
            .and_then(|&idx| self.observers.get(&idx))
            .map(|o| &o.core)
    }

    pub fn is_active(&self, orig_index: usize) -> bool {
        match self.threshold_observer_core() {
            None => true,
            Some(threshold) => self
                .observers
                .get(&orig_index)
                .is_some_and(|obs| observer_gt(&obs.core, threshold)),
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
        self.observers
            .values()
            .map(|o| o.core.observation_count * self.fading.powf(now - o.time_touched))
            .sum()
    }

    pub fn worst_index(&self, now: f64) -> Option<usize> {
        let sorted = self.indices_sorted_faded(now);
        let first = *sorted.first()?;
        let mut worst = first;
        for &idx in sorted.iter().skip(1) {
            let w = self.observers.get(&worst).unwrap();
            let o = self.observers.get(&idx).unwrap();
            if observer_is_worse(o, w, self.fading, now) {
                worst = idx;
            }
        }
        Some(worst)
    }

    pub fn insert(&mut self, coords: Vec<f64>, now: f64, orig_index: usize) {
        let obs = SDOstreamObserver::new(coords.clone(), now, orig_index);
        self.tree.insert(Point(coords), orig_index);
        self.observers.insert(orig_index, obs);
    }

    pub fn replace(&mut self, worst_index: usize, coords: Vec<f64>, now: f64, new_index: usize) {
        if let Some(old) = self.observers.remove(&worst_index) {
            self.tree.erase(&Point(old.core.coords));
        }
        self.insert(coords, now, new_index);
    }

    pub fn update_nearest(&mut self, nearest: &[(usize, f64)], now: f64) -> f64 {
        let mut nearest_sum = 0.0;
        for &(index, _) in nearest {
            if let Some(obs) = self.observers.get_mut(&index) {
                obs.core.observation_count *= self.fading.powf(now - obs.time_touched);
                obs.core.observation_count += 1.0;
                obs.time_touched = now;
                nearest_sum += obs.core.observation_count;
            }
        }
        nearest_sum
    }
}
