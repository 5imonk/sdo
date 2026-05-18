use std::collections::HashMap;
use std::sync::Arc;

use mtree::distance::EuclideanDistance;
use mtree::node::ObjectNode;
use mtree::{DuplicateKey, EntryId, MTree, Point};

use crate::observer::observer_gt;

/// Stabile Observer-Identität (monoton vergeben, nie wiederverwendet).
pub type ObserverIndex = usize;

/// Handle returned by [`SdoModel::insert_observer`]: logical index + current tree entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObserverHandle {
    pub observer_index: ObserverIndex,
    pub entry_id: EntryId,
}

/// Trained batch SDO model: observer coords in the M-Tree key, counts in the tree value.
pub struct SdoModel {
    pub(crate) tree: MTree<Point, f64>,
    pub(crate) next_observer_index: ObserverIndex,
    pub(crate) entry_by_observer: HashMap<ObserverIndex, EntryId>,
    pub(crate) observer_by_entry: HashMap<EntryId, ObserverIndex>,
    /// Live observers in insertion / sample order (length ≤ `k`).
    pub(crate) active_observers: Vec<ObserverIndex>,
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub n_features: usize,
}

impl SdoModel {
    /// Empty model (streaming bootstrap or tests).
    pub fn new_empty(k: usize, x: usize, rho: f64, n_features: usize) -> Self {
        Self {
            tree: MTree::with_distance(EuclideanDistance),
            next_observer_index: 0,
            entry_by_observer: HashMap::new(),
            observer_by_entry: HashMap::new(),
            active_observers: Vec::new(),
            k,
            x,
            rho,
            n_features,
        }
    }

    pub fn n_features(&self) -> usize {
        self.n_features
    }

    pub fn entry_id(&self, obs: ObserverIndex) -> Option<EntryId> {
        self.entry_by_observer.get(&obs).copied()
    }

    pub fn observer_index(&self, entry: EntryId) -> Option<ObserverIndex> {
        self.observer_by_entry.get(&entry).copied()
    }

    pub fn count(&self, obs: ObserverIndex) -> Option<f64> {
        let entry = self.entry_by_observer.get(&obs)?;
        self.tree.get(*entry).map(|n| n.payload())
    }

    pub fn set_count(&mut self, obs: ObserverIndex, count: f64) -> bool {
        let Some(&entry) = self.entry_by_observer.get(&obs) else {
            return false;
        };
        self.tree.update_value(entry, count)
    }

    pub fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        let entry = self.entry_by_observer.get(&obs)?;
        self.tree
            .get(*entry)
            .map(|n| n.key().coords().to_vec())
    }

    pub fn insert_observer(
        &mut self,
        coords: Vec<f64>,
        count: f64,
    ) -> std::result::Result<ObserverHandle, DuplicateKey> {
        let obs = self.next_observer_index;
        self.next_observer_index += 1;
        let entry_id = self.tree.insert(Point(coords), count)?;
        self.entry_by_observer.insert(obs, entry_id);
        self.observer_by_entry.insert(entry_id, obs);
        self.active_observers.push(obs);
        Ok(ObserverHandle {
            observer_index: obs,
            entry_id,
        })
    }

    pub fn remove_observer(&mut self, obs: ObserverIndex) -> bool {
        let Some(entry_id) = self.entry_by_observer.remove(&obs) else {
            return false;
        };
        self.observer_by_entry.remove(&entry_id);
        self.active_observers.retain(|&x| x != obs);
        self.tree.erase_by_id(entry_id)
    }

    /// All live tree entries as `(observer_index, node)` via [`MTree::iter`].
    pub fn iter_active_nodes(
        &self,
    ) -> impl Iterator<Item = (ObserverIndex, &Arc<ObjectNode<Point, f64>>)> + '_ {
        self.tree.iter().filter_map(|node| {
            let obs = self.observer_by_entry.get(&node.id).copied()?;
            Some((obs, node))
        })
    }

    /// k-nearest observers: `(ObserverIndex, distance)`.
    pub fn knn(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        if self.tree.size() == 0 {
            return Vec::new();
        }
        let needle = Point(point.to_vec());
        let k_neighbors = k_neighbors.min(self.tree.size());
        self.tree
            .knn_search(&needle, k_neighbors)
            .into_iter()
            .filter_map(|(node, d)| {
                let obs = self.observer_by_entry.get(&node.id).copied()?;
                Some((obs, d))
            })
            .collect()
    }

    pub fn n_observers(&self) -> usize {
        self.active_observers.len()
    }

    pub fn is_empty_observers(&self) -> bool {
        self.active_observers.is_empty()
    }

    pub fn active_observer_indices(&self) -> &[ObserverIndex] {
        &self.active_observers
    }

    pub fn k_idle(&self) -> usize {
        (self.rho * self.k as f64).floor() as usize
    }

    pub fn n_active_observers(&self) -> usize {
        self.k - self.k_idle()
    }

    /// Rank position of the first idle observer in count-sorted order (Python API).
    pub fn threshold_observer_idx(&self) -> usize {
        self.n_active_observers()
    }

    pub fn indices_sorted_by_count(&self) -> Vec<ObserverIndex> {
        let mut indices: Vec<ObserverIndex> = self.iter_active_observers().collect();
        indices.sort_by(|&a, &b| {
            let ca = self.count(a).unwrap_or(0.0);
            let cb = self.count(b).unwrap_or(0.0);
            cb.partial_cmp(&ca)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        indices
    }

    fn iter_active_observers(&self) -> impl Iterator<Item = ObserverIndex> + '_ {
        self.iter_active_nodes().map(|(obs, _)| obs)
    }

    pub fn observers_sorted(&self) -> Vec<ObserverIndex> {
        self.indices_sorted_by_count()
    }

    pub fn observers(&self) -> Vec<ObserverIndex> {
        self.observers_sorted()
    }

    pub fn observation_counts(&self) -> Vec<f64> {
        self.observers_sorted()
            .into_iter()
            .map(|obs| self.count(obs).unwrap_or(0.0))
            .collect()
    }

    pub fn threshold_observer(&self) -> Option<ObserverIndex> {
        if self.k_idle() == 0 {
            return None;
        }
        let sorted = self.indices_sorted_by_count();
        let pos = self.n_active_observers();
        sorted.get(pos).copied()
    }

    pub fn is_active(&self, obs: ObserverIndex) -> bool {
        if !self.entry_by_observer.contains_key(&obs) {
            return false;
        }
        match self.threshold_observer() {
            None => true,
            Some(threshold) => {
                let count = self.count(obs).unwrap_or(0.0);
                let tcount = self.count(threshold).unwrap_or(0.0);
                observer_gt(count, obs, tcount, threshold)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn assert_maps_consistent(&self) {
        assert_eq!(self.tree.iter().count(), self.active_observers.len());
        for node in self.tree.iter() {
            assert!(self.observer_by_entry.contains_key(&node.id));
        }
    }
}
