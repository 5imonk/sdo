// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;

use mtree::stats::DescendantCounter;
use mtree::{
    DuplicateKey, EntryId, EuclideanDistance, KnnConfig, MTree, Point, RangeSearchConfig,
    SearchConfig,
};

/// Stabile Observer-Identität (monoton vergeben, nie wiederverwendet).
pub type ObserverIndex = usize;

type ObserverTree = MTree<Point, f64, f64, DescendantCounter, EuclideanDistance>;

thread_local! {
    /// Reused needle buffer for point→kNN (avoids `Point(point.to_vec())` per query).
    static QUERY_NEEDLE: RefCell<Point> = const { RefCell::new(Point(Vec::new())) };
}

/// Fill the TLS needle from `coords` and run `f`. Not re-entrant on the same thread.
fn with_query_needle<R>(coords: &[f64], f: impl FnOnce(&Point) -> R) -> R {
    QUERY_NEEDLE.with(|cell| {
        let mut needle = cell.borrow_mut();
        needle.0.clear();
        needle.0.extend_from_slice(coords);
        f(&needle)
    })
}

/// M-Tree plus ObserverIndex ↔ EntryId maps.
pub(crate) struct TreeIndex {
    pub(crate) tree: ObserverTree,
    pub(crate) entry_by_observer: HashMap<ObserverIndex, EntryId>,
    pub(crate) observer_by_entry: HashMap<EntryId, ObserverIndex>,
}

impl TreeIndex {
    /// Builds the observer M-Tree with an All-Live kNN graph (`k_live`).
    ///
    /// Active-RkNN is enabled later via [`Self::enable_active_knn_graph`] when χ is known.
    pub(crate) fn new(expected_capacity: usize, k_live: usize) -> Self {
        let tree = if k_live > 0 {
            MTree::with_capacity_hint_knn_graph(expected_capacity, k_live.max(1), EuclideanDistance)
        } else {
            MTree::with_capacity_hint(expected_capacity, EuclideanDistance)
        };
        Self {
            tree,
            entry_by_observer: HashMap::new(),
            observer_by_entry: HashMap::new(),
        }
    }

    /// Enable the Active-only kNN graph (`k_active` = χ). No-op if already enabled.
    pub(crate) fn enable_active_knn_graph(&mut self, k_active: usize) {
        if k_active == 0 || self.tree.knn_graph_active_enabled() {
            return;
        }
        self.tree.enable_active_knn_graph(k_active.max(1));
    }

    /// Diff current Active-RkNN membership against `want_active` and apply it.
    pub(crate) fn sync_active_membership(
        &mut self,
        want_active: impl Iterator<Item = ObserverIndex>,
    ) {
        if !self.tree.knn_graph_active_enabled() {
            return;
        }
        let want: HashMap<EntryId, ()> = want_active
            .filter_map(|obs| self.entry_by_observer.get(&obs).copied())
            .map(|e| (e, ()))
            .collect();
        let mut to_active = Vec::new();
        let mut to_idle = Vec::new();
        for &entry in self.observer_by_entry.keys() {
            let is = self.tree.is_active_member(entry);
            let should = want.contains_key(&entry);
            if should && !is {
                to_active.push(entry);
            } else if is && !should {
                to_idle.push(entry);
            }
        }
        self.tree.set_active_membership(&to_active, &to_idle);
    }

    /// χ-th Active-graph distance if the Active kNN graph is warm.
    pub(crate) fn active_graph_rank_distance(&self, obs: ObserverIndex, chi: usize) -> Option<f64> {
        if chi == 0 {
            return None;
        }
        let entry = *self.entry_by_observer.get(&obs)?;
        let list = self.tree.knn_graph_active_neighbors(entry)?;
        let d = list.get(chi - 1)?.1;
        d.is_finite().then_some(d)
    }

    /// x-th All-Live-graph distance if the Live kNN graph is warm.
    pub(crate) fn live_graph_rank_distance(&self, obs: ObserverIndex, x: usize) -> Option<f64> {
        if x == 0 {
            return None;
        }
        let entry = *self.entry_by_observer.get(&obs)?;
        let list = self.tree.knn_graph_neighbors(entry)?;
        let d = list.get(x - 1)?.1;
        d.is_finite().then_some(d)
    }

    /// Forward All-Live neighbors from the materialised graph (up to `limit`).
    pub(crate) fn live_graph_neighbors(
        &self,
        obs: ObserverIndex,
        limit: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        let entry = *self.entry_by_observer.get(&obs)?;
        let list = self.tree.knn_graph_neighbors(entry)?;
        let take = if limit == 0 {
            list.len()
        } else {
            limit.min(list.len())
        };
        Some(
            list[..take]
                .iter()
                .filter_map(|(id, d)| {
                    let obs = self.observer_by_entry.get(id).copied()?;
                    Some((obs, *d))
                })
                .collect(),
        )
    }

    /// Forward Active neighbors from the materialised graph (up to `limit`).
    pub(crate) fn active_graph_neighbors(
        &self,
        obs: ObserverIndex,
        limit: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        let entry = *self.entry_by_observer.get(&obs)?;
        let list = self.tree.knn_graph_active_neighbors(entry)?;
        let take = if limit == 0 {
            list.len()
        } else {
            limit.min(list.len())
        };
        Some(
            list[..take]
                .iter()
                .filter_map(|(id, d)| {
                    let obs = self.observer_by_entry.get(id).copied()?;
                    Some((obs, *d))
                })
                .collect(),
        )
    }

    /// Batched k-NN from stored observers. Result length matches `obs`; unknown → `None`.
    pub(crate) fn knn_from_observer_batch(
        &self,
        obs: &[ObserverIndex],
        k_neighbors: usize,
        include_self: bool,
    ) -> Vec<Option<Vec<(ObserverIndex, f64)>>> {
        let mut out = vec![None; obs.len()];
        let mut entries = Vec::with_capacity(obs.len());
        let mut positions = Vec::with_capacity(obs.len());
        for (i, &o) in obs.iter().enumerate() {
            if let Some(entry) = self.entry_id(o) {
                #[cfg(feature = "profile")]
                crate::profile::record_query();
                entries.push(entry);
                positions.push(i);
            }
        }
        if entries.is_empty() {
            return out;
        }
        let results = self
            .tree
            .knn_from_observer_batch(&entries, k_neighbors, include_self);
        for (pos, hits) in positions.into_iter().zip(results) {
            out[pos] = hits.map(|h| self.map_knn_hits(h));
        }
        out
    }

    /// Batched Active-graph neighbors. Result length matches `obs`; unknown / cold graph → `None`.
    ///
    /// `limit == 0` returns the full stored list, matching [`Self::active_graph_neighbors`].
    pub(crate) fn active_graph_neighbors_batch(
        &self,
        obs: &[ObserverIndex],
        limit: usize,
    ) -> Vec<Option<Vec<(ObserverIndex, f64)>>> {
        let mut out = vec![None; obs.len()];
        let mut entries = Vec::with_capacity(obs.len());
        let mut positions = Vec::with_capacity(obs.len());
        for (i, &o) in obs.iter().enumerate() {
            if let Some(entry) = self.entry_id(o) {
                entries.push(entry);
                positions.push(i);
            }
        }
        if entries.is_empty() {
            return out;
        }
        let mtree_limit = if limit == 0 { usize::MAX } else { limit };
        let results = self
            .tree
            .active_graph_neighbors_batch(&entries, mtree_limit);
        for (pos, hits) in positions.into_iter().zip(results) {
            out[pos] = hits.map(|h| self.map_knn_hits(h));
        }
        out
    }

    /// Reverse-kNN over all live observers (`d(needle,o) ≤ knnDist_k(o)`).
    pub(crate) fn rknn(&self, point: &[f64], k: usize) -> Option<Vec<(ObserverIndex, f64)>> {
        if !self.tree.knn_graph_enabled() || k == 0 {
            return None;
        }
        with_query_needle(point, |needle| {
            let hits = self.tree.rknn_search(needle, k)?;
            Some(self.map_knn_hits(hits))
        })
    }

    /// Reverse-kNN from a stored observer (without self).
    pub(crate) fn rknn_from_observer(
        &self,
        obs: ObserverIndex,
        k: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        if !self.tree.knn_graph_enabled() || k == 0 {
            return None;
        }
        let entry = self.entry_id(obs)?;
        let hits = self.tree.rknn_from_entry(entry, k)?;
        Some(self.map_knn_hits(hits))
    }

    /// Active reverse-kNN for a needle point.
    pub(crate) fn rknn_active(&self, point: &[f64], k: usize) -> Option<Vec<(ObserverIndex, f64)>> {
        if !self.tree.knn_graph_active_enabled() || k == 0 {
            return None;
        }
        with_query_needle(point, |needle| {
            let hits = self.tree.rknn_active_search(needle, k)?;
            Some(self.map_knn_hits(hits))
        })
    }

    /// Active reverse-kNN from a stored observer (without self).
    pub(crate) fn rknn_active_from_observer(
        &self,
        obs: ObserverIndex,
        k: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        if !self.tree.knn_graph_active_enabled() || k == 0 {
            return None;
        }
        let entry = self.entry_id(obs)?;
        let hits = self.tree.rknn_active_from_entry(entry, k)?;
        Some(self.map_knn_hits(hits))
    }

    /// Distance from an external point (needle ε = 0) to a live observer.
    pub(crate) fn distance_point_to_observer(
        &self,
        point: &[f64],
        obs: ObserverIndex,
    ) -> Option<f64> {
        let entry = *self.entry_by_observer.get(&obs)?;
        let key = self.tree.key(entry)?;
        let eps = self.tree.epsilon(entry)?;
        let base = EuclideanDistance::distance_slice(point, key.coords());
        Some(base + eps.abs())
    }

    pub(crate) fn contains(&self, obs: ObserverIndex) -> bool {
        self.entry_by_observer.contains_key(&obs)
    }

    pub(crate) fn entry_id(&self, obs: ObserverIndex) -> Option<EntryId> {
        self.entry_by_observer.get(&obs).copied()
    }

    pub(crate) fn observer_index(&self, entry: EntryId) -> Option<ObserverIndex> {
        self.observer_by_entry.get(&entry).copied()
    }

    pub(crate) fn count(&self, obs: ObserverIndex) -> Option<f64> {
        let entry = self.entry_by_observer.get(&obs)?;
        self.tree.payload(*entry)
    }

    pub(crate) fn set_count(&mut self, obs: ObserverIndex, count: f64) -> bool {
        let Some(&entry) = self.entry_by_observer.get(&obs) else {
            return false;
        };
        self.tree.update_value(entry, count)
    }

    pub(crate) fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        let entry = self.entry_by_observer.get(&obs)?;
        self.tree.key(*entry).map(|key| key.coords().to_vec())
    }

    /// M-Tree metric between two live observers: `‖coords‖₂ + |ε_a − ε_b|`.
    ///
    /// Must match tree kNN/annulus distances. Plain Euclidean without the identity
    /// epsilons is **not** unique when two observers share coordinates.
    pub(crate) fn distance_between(&self, a: ObserverIndex, b: ObserverIndex) -> Option<f64> {
        if a == b {
            return Some(0.0);
        }
        let entry_a = *self.entry_by_observer.get(&a)?;
        let entry_b = *self.entry_by_observer.get(&b)?;
        let key_a = self.tree.key(entry_a)?;
        let key_b = self.tree.key(entry_b)?;
        let eps_a = self.tree.epsilon(entry_a)?;
        let eps_b = self.tree.epsilon(entry_b)?;
        let base = EuclideanDistance::distance_slice(key_a.coords(), key_b.coords());
        Some(base + (eps_a - eps_b).abs())
    }

    /// Insert under a known observer index (maps + tree).
    ///
    /// `identity` is the M-Tree uniqueness source (row index, timestamp bits, …), not the slot.
    pub(crate) fn insert<I: Hash>(
        &mut self,
        obs: ObserverIndex,
        coords: Vec<f64>,
        count: f64,
        identity: &I,
    ) -> std::result::Result<EntryId, DuplicateKey> {
        let entry_id = self
            .tree
            .insert_with_identity(Point(coords), count, identity)?;
        self.entry_by_observer.insert(obs, entry_id);
        self.observer_by_entry.insert(entry_id, obs);
        Ok(entry_id)
    }

    pub(crate) fn remove(&mut self, obs: ObserverIndex) -> bool {
        let Some(entry_id) = self.entry_by_observer.remove(&obs) else {
            return false;
        };
        self.observer_by_entry.remove(&entry_id);
        self.tree.erase_by_id(entry_id)
    }

    pub(crate) fn iter_nodes(&self) -> impl Iterator<Item = (ObserverIndex, EntryId)> + '_ {
        self.tree.iter().filter_map(|id| {
            let obs = self.observer_by_entry.get(&id).copied()?;
            Some((obs, id))
        })
    }

    fn map_knn_hits(&self, hits: Vec<(EntryId, f64)>) -> Vec<(ObserverIndex, f64)> {
        hits.into_iter()
            .filter_map(|(id, d)| {
                let obs = self.observer_by_entry.get(&id).copied()?;
                Some((obs, d))
            })
            .collect()
    }

    fn seed_entry(&self, seed: Option<ObserverIndex>) -> Option<EntryId> {
        seed.and_then(|obs| self.entry_id(obs))
    }

    /// k-NN from a needle point. Optional `seed` is a known nearby observer for pruning.
    pub(crate) fn knn(
        &self,
        point: &[f64],
        k_neighbors: usize,
        seed: Option<ObserverIndex>,
    ) -> Vec<(ObserverIndex, f64)> {
        #[cfg(feature = "profile")]
        crate::profile::record_query();
        if self.tree.size() == 0 || k_neighbors == 0 {
            return Vec::new();
        }
        let k_neighbors = k_neighbors.min(self.tree.size());
        let mut cfg = KnnConfig::new();
        if let Some(id) = self.seed_entry(seed) {
            cfg = cfg.seed(id);
        }
        with_query_needle(point, |needle| {
            self.map_knn_hits(self.tree.knn_search(needle, k_neighbors, cfg))
        })
    }

    /// k-NN that continues until `k_neighbors` hits pass `is_active`.
    pub(crate) fn knn_filtered(
        &self,
        point: &[f64],
        k_neighbors: usize,
        seed: Option<ObserverIndex>,
        is_active: impl Fn(EntryId, &f64) -> bool,
    ) -> Vec<(ObserverIndex, f64)> {
        #[cfg(feature = "profile")]
        crate::profile::record_query();
        if self.tree.size() == 0 || k_neighbors == 0 {
            return Vec::new();
        }
        let k_neighbors = k_neighbors.min(self.tree.size());
        let mut cfg = KnnConfig::new().with_active(is_active);
        if let Some(id) = self.seed_entry(seed) {
            cfg = cfg.seed(id);
        }
        with_query_needle(point, |needle| {
            self.map_knn_hits(self.tree.knn_search(needle, k_neighbors, cfg))
        })
    }

    /// k-NN from a stored observer. `None` if `obs` is not in the tree.
    pub(crate) fn knn_from_entry(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        #[cfg(feature = "profile")]
        crate::profile::record_query();
        let entry = self.entry_id(obs)?;
        if k_neighbors == 0 {
            return Some(Vec::new());
        }
        let hits = self
            .tree
            .knn_from_entry(entry, k_neighbors, include_self, ())?;
        Some(self.map_knn_hits(hits))
    }

    /// Filtered k-NN from a stored observer. `None` if `obs` is not in the tree.
    pub(crate) fn knn_filtered_from_entry(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
        is_active: impl Fn(EntryId, &f64) -> bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        #[cfg(feature = "profile")]
        crate::profile::record_query();
        let entry = self.entry_id(obs)?;
        if k_neighbors == 0 {
            return Some(Vec::new());
        }
        let cfg = KnnConfig::new().with_active(is_active);
        let hits = self
            .tree
            .knn_from_entry(entry, k_neighbors, include_self, cfg)?;
        Some(self.map_knn_hits(hits))
    }

    /// All other live observers with `min < dist ≤ max` (`min = None` → ball `dist ≤ max`).
    pub(crate) fn neighbors_annulus_from_entry(
        &self,
        obs: ObserverIndex,
        min_radius: Option<f64>,
        max_radius: f64,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        #[cfg(feature = "profile")]
        crate::profile::record_query();
        let entry = self.entry_id(obs)?;
        let needle = self.tree.key(entry)?;
        let self_id = entry;
        let hits: Vec<(ObserverIndex, f64)> = if let Some(min_r) = min_radius {
            self.tree
                .search(&needle, SearchConfig::new(min_r, max_radius))
                .filter_map(|(hit, d)| {
                    if hit == self_id {
                        return None;
                    }
                    let idx = self.observer_by_entry.get(&hit).copied()?;
                    Some((idx, d))
                })
                .collect()
        } else {
            self.tree
                .range_search(&needle, RangeSearchConfig::new(max_radius))
                .filter_map(|(hit, d)| {
                    if hit == self_id {
                        return None;
                    }
                    let idx = self.observer_by_entry.get(&hit).copied()?;
                    Some((idx, d))
                })
                .collect()
        };
        Some(hits)
    }
}
