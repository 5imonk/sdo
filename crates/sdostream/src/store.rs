use std::collections::HashMap;

use mtree::distance::EuclideanDistance;
use mtree::{MTree, Point};

use crate::observer::{observer_is_worse, FadedSortKey, StreamObserver};

/// Dynamic observer model: spatial index + sort order by faded observations.
pub struct ObserverStore {
    observers: HashMap<usize, StreamObserver>,
    tree: MTree<Point, usize>,
    fading: f64,
    pub(crate) next_index: usize,
}

impl ObserverStore {
    pub fn new(fading: f64) -> Self {
        Self {
            observers: HashMap::new(),
            tree: MTree::with_distance(EuclideanDistance),
            fading,
            next_index: 0,
        }
    }

    pub fn alloc_index(&mut self) -> usize {
        let idx = self.next_index;
        self.next_index += 1;
        idx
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

    fn max_time_touched(&self, now: f64) -> f64 {
        self.observers
            .values()
            .map(|o| o.time_touched)
            .fold(now, f64::max)
    }

    /// Indices in multiset order (faded P descending).
    pub fn indices_sorted(&self, now: f64) -> Vec<usize> {
        let common = self.max_time_touched(now);
        let mut keys: Vec<FadedSortKey> = self
            .observers
            .values()
            .map(|o| FadedSortKey {
                faded_p: o.faded_observations(self.fading, now, common),
                index: o.index,
            })
            .collect();
        keys.sort_by(|a, b| a.cmp(b));
        keys.into_iter().map(|k| k.index).collect()
    }

    pub fn get(&self, index: usize) -> Option<&StreamObserver> {
        self.observers.get(&index)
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

    /// Sum of faded observations at `now` (before nearest-neighbor bumps).
    pub fn observations_sum(&self, now: f64) -> f64 {
        self.observers
            .values()
            .map(|o| o.observations * self.fading.powf(now - o.time_touched))
            .sum()
    }

    /// Index of the worst observer for replacement at `now`.
    pub fn worst_index(&self, now: f64) -> Option<usize> {
        let sorted = self.indices_sorted(now);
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

    pub fn insert_new(&mut self, coords: Vec<f64>, now: f64, index: usize) {
        let obs = StreamObserver::new(coords.clone(), 1.0, now, index);
        self.tree.insert(Point(coords), index);
        self.observers.insert(index, obs);
    }

    pub fn replace_worst(&mut self, worst_index: usize, coords: Vec<f64>, now: f64, new_index: usize) {
        if let Some(old) = self.observers.remove(&worst_index) {
            self.tree.erase(&Point(old.coords));
        }
        self.insert_new(coords, now, new_index);
    }

    /// Fade, increment observation count, and touch time for nearest observers.
    pub fn update_nearest(&mut self, nearest: &[(usize, f64)], now: f64) -> f64 {
        let mut nearest_sum = 0.0;
        for &(index, _) in nearest {
            if let Some(obs) = self.observers.get_mut(&index) {
                obs.observations *= self.fading.powf(now - obs.time_touched);
                obs.observations += 1.0;
                obs.time_touched = now;
                nearest_sum += obs.observations;
            }
        }
        nearest_sum
    }
}
