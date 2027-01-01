// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use std::hash::Hash;

use mtree::{DuplicateKey, EntryId};

use crate::config::SdoConfig;
use crate::observer::observer_gt;
use crate::tree_index::TreeIndex;

pub use crate::tree_index::ObserverIndex;

/// Handle returned by [`SdoModel::insert_observer`]: logical index + current tree entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObserverHandle {
    pub observer_index: ObserverIndex,
    pub entry_id: EntryId,
}

/// Cached SDO active/idle cutoff (count-sorted rank).
///
/// Shared by batch [`SdoModel`] and streaming models: `ref_time` is `None` for static
/// (raw counts) and `Some(t)` when counts were faded to a common stream time `t`.
#[derive(Clone, Copy, Debug)]
pub enum ActiveCutoff {
    /// `k_idle == 0`: every live observer is active.
    AllActive,
    /// First idle observer after sorting by count desc (tie-break index asc).
    FirstIdle {
        obs: ObserverIndex,
        count: f64,
        /// `None` = static (raw counts). `Some(t)` = stream faded-at-`t`.
        ref_time: Option<f64>,
    },
}

/// Trained batch SDO model: observer coords in the M-Tree key, counts in the tree value.
pub struct SdoModel {
    pub(crate) live: TreeIndex,
    pub(crate) next_observer_index: ObserverIndex,
    /// Live observers currently in the tree (length ≤ `k`); not SDO active vs idle.
    pub(crate) observers: Vec<ObserverIndex>,
    /// Cached active/idle cutoff; `None` means dirty (recompute on fit / uncached path).
    active_cutoff: Option<ActiveCutoff>,
    /// Bumped when the active set may change (cutoff cache invalidate).
    active_epoch: u64,
    pub k: usize,
    pub x: usize,
    pub rho: f64,
    pub n_features: usize,
}

impl SdoModel {
    /// New model from config.
    ///
    /// Enables the All-Live kNN graph with `k_max = x`. Active-RkNN is enabled later via
    /// [`Self::enable_active_knn_graph`] when χ is known (clustering).
    pub fn new(config: &SdoConfig) -> Self {
        Self {
            live: TreeIndex::new(config.k, config.x),
            next_observer_index: 0,
            observers: Vec::new(),
            active_cutoff: None,
            active_epoch: 0,
            k: config.k,
            x: config.x,
            rho: config.rho,
            n_features: config.n_features,
        }
    }

    /// Enable Active-RkNN with `k_active = chi` (idempotent).
    pub fn enable_active_knn_graph(&mut self, chi: usize) {
        self.live.enable_active_knn_graph(chi);
    }

    /// Monotonic counter: rises when the SDO-active set may have changed.
    pub fn active_epoch(&self) -> u64 {
        self.active_epoch
    }

    pub fn n_features(&self) -> usize {
        self.n_features
    }

    pub fn entry_id(&self, obs: ObserverIndex) -> Option<EntryId> {
        self.live.entry_id(obs)
    }

    pub fn observer_index(&self, entry: EntryId) -> Option<ObserverIndex> {
        self.live.observer_index(entry)
    }

    pub fn count(&self, obs: ObserverIndex) -> Option<f64> {
        self.live.count(obs)
    }

    pub fn set_count(&mut self, obs: ObserverIndex, count: f64) -> bool {
        let ok = self.live.set_count(obs, count);
        if ok {
            self.invalidate_threshold_cache();
        }
        ok
    }

    pub fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        self.live.coords(obs)
    }

    /// M-Tree observer–observer distance including identity epsilons
    /// (`d + |ε_a − ε_b|`). See [`crate::tree_index::TreeIndex::distance_between`].
    pub fn distance_between(&self, a: ObserverIndex, b: ObserverIndex) -> Option<f64> {
        self.live.distance_between(a, b)
    }

    pub fn insert_observer<I: Hash>(
        &mut self,
        coords: Vec<f64>,
        count: f64,
        identity: &I,
    ) -> std::result::Result<ObserverHandle, DuplicateKey> {
        let obs = self.next_observer_index;
        self.next_observer_index += 1;
        let entry_id = self.live.insert(obs, coords, count, identity)?;
        self.observers.push(obs);
        self.invalidate_threshold_cache();
        Ok(ObserverHandle {
            observer_index: obs,
            entry_id,
        })
    }

    pub fn remove_observer(&mut self, obs: ObserverIndex) -> bool {
        if !self.live.remove(obs) {
            return false;
        }
        self.observers.retain(|&x| x != obs);
        self.invalidate_threshold_cache();
        true
    }

    /// All live tree entries as `(observer_index, entry_id)` via [`MTree::iter`].
    pub fn iter_nodes(&self) -> impl Iterator<Item = (ObserverIndex, EntryId)> + '_ {
        self.live.iter_nodes()
    }

    /// k-nearest live observers: `(ObserverIndex, distance)`.
    ///
    /// `seed` is an optional known nearby observer for M-Tree pruning.
    pub fn knn(
        &self,
        point: &[f64],
        k_neighbors: usize,
        seed: Option<ObserverIndex>,
    ) -> Vec<(ObserverIndex, f64)> {
        self.live.knn(point, k_neighbors, seed)
    }

    #[allow(clippy::redundant_closure)]
    /// k-NN that continues until `k_neighbors` hits pass `is_active`.
    ///
    /// Used by streaming models with a faded active predicate; prefer [`Self::knn_active`]
    /// for batch models.
    pub fn knn_filtered(
        &self,
        point: &[f64],
        k_neighbors: usize,
        seed: Option<ObserverIndex>,
        is_active: impl Fn(ObserverIndex) -> bool,
    ) -> Vec<(ObserverIndex, f64)> {
        self.live
            .knn_filtered(point, k_neighbors, seed, |entry_id, _count| {
                self.live
                    .observer_index(entry_id)
                    .is_some_and(|obs| is_active(obs))
            })
    }

    /// k-nearest **active** observers via filtered live-tree kNN.
    ///
    /// Call [`Self::fit`] first when scoring in parallel so the cutoff is cached.
    /// `seed` is an optional known nearby observer for M-Tree pruning.
    pub fn knn_active(
        &self,
        point: &[f64],
        k_neighbors: usize,
        seed: Option<ObserverIndex>,
    ) -> Vec<(ObserverIndex, f64)> {
        self.knn_filtered(point, k_neighbors, seed, |obs| self.is_active(obs))
    }

    /// k-NN from a stored observer. `None` if `obs` is not in the tree.
    pub fn knn_from_observer(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live.knn_from_entry(obs, k_neighbors, include_self)
    }

    #[allow(clippy::redundant_closure)]
    /// Filtered k-NN from a stored observer (custom active predicate).
    pub fn knn_filtered_from_observer(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
        is_active: impl Fn(ObserverIndex) -> bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live
            .knn_filtered_from_entry(obs, k_neighbors, include_self, |entry_id, _count| {
                self.live
                    .observer_index(entry_id)
                    .is_some_and(|idx| is_active(idx))
            })
    }

    /// k-nearest **active** observers from a stored observer.
    ///
    /// Call [`Self::fit`] first when scoring in parallel so the cutoff is cached.
    pub fn knn_active_from_observer(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.knn_filtered_from_observer(obs, k_neighbors, include_self, |idx| self.is_active(idx))
    }

    /// Other live observers in `min < dist ≤ max` (`min = None` → `dist ≤ max`). No active filter.
    pub fn neighbors_annulus_from_observer(
        &self,
        obs: ObserverIndex,
        min_radius: Option<f64>,
        max_radius: f64,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live
            .neighbors_annulus_from_entry(obs, min_radius, max_radius)
    }

    /// x-th All-Live-graph distance, if the Live kNN graph is warm.
    pub fn live_graph_rank_distance(&self, obs: ObserverIndex, x: usize) -> Option<f64> {
        self.live.live_graph_rank_distance(obs, x)
    }

    /// Forward All-Live neighbors from the materialised graph.
    pub fn live_graph_neighbors(
        &self,
        obs: ObserverIndex,
        limit: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live.live_graph_neighbors(obs, limit)
    }

    /// Forward Active neighbors from the materialised graph.
    pub fn active_graph_neighbors(
        &self,
        obs: ObserverIndex,
        limit: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live.active_graph_neighbors(obs, limit)
    }

    /// Batched k-NN from stored observers. Result length matches `obs`; unknown → `None`.
    pub fn knn_from_observer_batch(
        &self,
        obs: &[ObserverIndex],
        k_neighbors: usize,
        include_self: bool,
    ) -> Vec<Option<Vec<(ObserverIndex, f64)>>> {
        self.live
            .knn_from_observer_batch(obs, k_neighbors, include_self)
    }

    /// Batched Active-graph neighbors. Result length matches `obs`; unknown / cold graph → `None`.
    pub fn active_graph_neighbors_batch(
        &self,
        obs: &[ObserverIndex],
        limit: usize,
    ) -> Vec<Option<Vec<(ObserverIndex, f64)>>> {
        self.live.active_graph_neighbors_batch(obs, limit)
    }

    /// Reverse-kNN over live observers.
    pub fn rknn(&self, point: &[f64], k: usize) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live.rknn(point, k)
    }

    /// Reverse-kNN from a stored observer.
    pub fn rknn_from_observer(
        &self,
        obs: ObserverIndex,
        k: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live.rknn_from_observer(obs, k)
    }

    /// Active reverse-kNN for a needle point.
    pub fn rknn_active(&self, point: &[f64], k: usize) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live.rknn_active(point, k)
    }

    /// Active reverse-kNN from a stored observer.
    pub fn rknn_active_from_observer(
        &self,
        obs: ObserverIndex,
        k: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.live.rknn_active_from_observer(obs, k)
    }

    /// Distance from an external point to a live observer (needle ε = 0).
    pub fn distance_point_to_observer(&self, point: &[f64], obs: ObserverIndex) -> Option<f64> {
        self.live.distance_point_to_observer(point, obs)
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

    /// Sort **all live** observers by count desc, then index asc.
    pub fn indices_sorted_by_count(&self) -> Vec<ObserverIndex> {
        let mut indices: Vec<ObserverIndex> = self.iter_observers().collect();
        indices.sort_by(|&a, &b| {
            let ca = self.count(a).unwrap_or(0.0);
            let cb = self.count(b).unwrap_or(0.0);
            crate::cmp_f64(cb, ca).then_with(|| a.cmp(&b))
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

    pub fn invalidate_threshold_cache(&mut self) {
        self.active_cutoff = None;
        self.active_epoch = self.active_epoch.wrapping_add(1);
    }

    /// Cached active/idle cutoff, if warmed by [`Self::fit`] or [`Self::set_active_cutoff`].
    pub fn active_cutoff_cached(&self) -> Option<ActiveCutoff> {
        self.active_cutoff
    }

    /// Install a precomputed cutoff (e.g. stream faded ranking). Clears with `None`.
    pub fn set_active_cutoff(&mut self, cutoff: Option<ActiveCutoff>) {
        self.active_cutoff = cutoff;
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
                ref_time: None,
            },
            None => ActiveCutoff::AllActive,
        }
    }

    /// Compute and cache the active/idle cutoff (one sort). Call before parallel scoring.
    pub fn fit(&mut self) {
        if self.active_cutoff.is_none() {
            self.active_cutoff = Some(self.compute_active_cutoff());
            self.sync_active_knn_graph();
        }
    }

    /// Push the current batch SDO-active set into the M-Tree Active-RkNN layer.
    pub fn sync_active_knn_graph(&mut self) {
        let actives: Vec<ObserverIndex> = self
            .observers
            .iter()
            .copied()
            .filter(|&obs| self.is_active(obs))
            .collect();
        self.sync_active_knn_graph_members(actives.into_iter());
    }

    /// Push an explicit active set into the M-Tree Active-RkNN layer (e.g. stream faded actives).
    pub fn sync_active_knn_graph_members(
        &mut self,
        want_active: impl Iterator<Item = ObserverIndex>,
    ) {
        self.live.sync_active_membership(want_active);
    }

    /// χ-th distance from the Active kNN graph, if warm.
    pub fn active_graph_rank_distance(&self, obs: ObserverIndex, chi: usize) -> Option<f64> {
        self.live.active_graph_rank_distance(obs, chi)
    }

    fn active_cutoff(&self) -> ActiveCutoff {
        match self.active_cutoff {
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
        if !self.live.contains(obs) {
            return false;
        }
        match self.active_cutoff() {
            ActiveCutoff::AllActive => true,
            ActiveCutoff::FirstIdle {
                obs: threshold_obs,
                count: threshold_count,
                ref_time: _,
            } => {
                let count = self.count(obs).unwrap_or(0.0);
                observer_gt(count, obs, threshold_count, threshold_obs)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn assert_maps_consistent(&self) {
        assert_eq!(self.live.tree.iter().count(), self.observers.len());
        for id in self.live.tree.iter() {
            assert!(self.live.observer_by_entry.contains_key(&id));
        }
    }

    #[cfg(test)]
    pub(crate) fn threshold_cache_is_some(&self) -> bool {
        self.active_cutoff.is_some()
    }
}
