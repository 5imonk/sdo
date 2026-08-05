use std::collections::HashMap;
use std::sync::Arc;

use mtree::distance::EuclideanDistance;
use mtree::node::ObjectNode;
use mtree::{DuplicateKey, EntryId, MTree, Point};

use crate::config::SdoConfig;
use crate::observer::observer_gt;

/// Stabile Observer-Identität (monoton vergeben, nie wiederverwendet).
pub type ObserverIndex = usize;

/// Handle returned by [`SdoModel::insert_observer`]: logical index + current tree entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObserverHandle {
    pub observer_index: ObserverIndex,
    pub entry_id: EntryId,
}

/// Cached SDO active/idle cutoff (count-sorted rank).
#[derive(Clone, Copy, Debug)]
enum ActiveCutoff {
    /// `k_idle == 0`: every live observer is active.
    AllActive,
    /// First idle observer after sorting by count desc (tie-break index asc).
    FirstIdle { obs: ObserverIndex, count: f64 },
}

/// Trained batch SDO model: observer coords in the M-Tree key, counts in the tree value.
pub struct SdoModel {
    pub(crate) tree: MTree<Point, f64>,
    pub(crate) next_observer_index: ObserverIndex,
    pub(crate) entry_by_observer: HashMap<ObserverIndex, EntryId>,
    pub(crate) observer_by_entry: HashMap<EntryId, ObserverIndex>,
    /// Live observers currently in the tree (length ≤ `k`); not SDO active vs idle.
    pub(crate) observers: Vec<ObserverIndex>,
    /// Cached active/idle cutoff; `None` means dirty (recompute on ensure / uncached path).
    threshold_cache: Option<ActiveCutoff>,
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub n_features: usize,
}

impl SdoModel {
    /// New model from config.
    pub fn new(config: &SdoConfig) -> Self {
        Self {
            tree: MTree::with_distance(EuclideanDistance),
            next_observer_index: 0,
            entry_by_observer: HashMap::new(),
            observer_by_entry: HashMap::new(),
            observers: Vec::new(),
            threshold_cache: None,
            k: config.k,
            x: config.x,
            rho: config.rho,
            n_features: config.n_features,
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
        let ok = self.tree.update_value(entry, count);
        if ok {
            self.invalidate_active_threshold();
        }
        ok
    }

    pub fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        let entry = self.entry_by_observer.get(&obs)?;
        self.tree.get(*entry).map(|n| n.key().coords().to_vec())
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
        self.observers.push(obs);
        self.invalidate_active_threshold();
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
        self.observers.retain(|&x| x != obs);
        self.invalidate_active_threshold();
        self.tree.erase_by_id(entry_id)
    }

    /// All  tree entries as `(observer_index, node)` via [`MTree::iter`].
    pub fn iter_nodes(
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
        self.observers.len()
    }

    pub fn is_empty_observers(&self) -> bool {
        self.observers.is_empty()
    }

    /// Indices of live observers currently in the tree (not filtered by SDO active/idle).
    pub fn observer_indices(&self) -> &[ObserverIndex] {
        &self.observers
    }

    pub fn k_idle(&self) -> usize {
        (self.rho * self.k as f64).floor() as usize
    }

    /// Target number of SDO-active observers: `k - ⌊ρ·k⌋`.
    pub fn n_active_observers(&self) -> usize {
        self.k - self.k_idle()
    }

    /// Rank position of the first idle observer in count-sorted order (Python API).
    pub fn threshold_observer_idx(&self) -> usize {
        self.n_active_observers()
    }

    /// Sort **all live** observers by count desc, then index asc.
    pub fn indices_sorted_by_count(&self) -> Vec<ObserverIndex> {
        let mut indices: Vec<ObserverIndex> = self.iter_observers().collect();
        indices.sort_by(|&a, &b| {
            let ca = self.count(a).unwrap_or(0.0);
            let cb = self.count(b).unwrap_or(0.0);
            cb.partial_cmp(&ca)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        indices
    }

    fn iter_observers(&self) -> impl Iterator<Item = ObserverIndex> + '_ {
        self.iter_nodes().map(|(obs, _)| obs)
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

    fn invalidate_active_threshold(&mut self) {
        self.threshold_cache = None;
    }

    fn compute_active_cutoff(&self) -> ActiveCutoff {
        if self.k_idle() == 0 {
            return ActiveCutoff::AllActive;
        }
        let sorted = self.indices_sorted_by_count();
        let pos = self.n_active_observers();
        match sorted.get(pos).copied() {
            Some(obs) => ActiveCutoff::FirstIdle {
                obs,
                count: self.count(obs).unwrap_or(0.0),
            },
            None => ActiveCutoff::AllActive,
        }
    }

    /// Compute and cache the active/idle cutoff (one sort). Call before parallel scoring.
    pub fn ensure_active_threshold(&mut self) {
        if self.threshold_cache.is_none() {
            self.threshold_cache = Some(self.compute_active_cutoff());
        }
    }

    fn active_cutoff(&self) -> ActiveCutoff {
        match self.threshold_cache {
            Some(c) => c,
            None => self.compute_active_cutoff(),
        }
    }

    /// First idle observer in count-sorted order, or `None` if all are active.
    pub fn threshold_observer(&self) -> Option<ObserverIndex> {
        match self.active_cutoff() {
            ActiveCutoff::AllActive => None,
            ActiveCutoff::FirstIdle { obs, .. } => Some(obs),
        }
    }

    /// Whether `obs` is SDO-active (strictly before the idle cutoff in count order).
    pub fn is_active(&self, obs: ObserverIndex) -> bool {
        if !self.entry_by_observer.contains_key(&obs) {
            return false;
        }
        match self.active_cutoff() {
            ActiveCutoff::AllActive => true,
            ActiveCutoff::FirstIdle {
                obs: threshold,
                count: tcount,
            } => {
                let count = self.count(obs).unwrap_or(0.0);
                observer_gt(count, obs, tcount, threshold)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn assert_maps_consistent(&self) {
        assert_eq!(self.tree.iter().count(), self.observers.len());
        for node in self.tree.iter() {
            assert!(self.observer_by_entry.contains_key(&node.id));
        }
    }

    #[cfg(test)]
    pub(crate) fn threshold_cache_is_some(&self) -> bool {
        self.threshold_cache.is_some()
    }
}
