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

/// Which observer M-Tree to use on [`SdoModel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TreeKind {
    Live,
    Active,
}

/// M-Tree plus ObserverIndex ↔ EntryId maps (shared by live and active indexes).
pub(crate) struct TreeIndex {
    pub(crate) tree: MTree<Point, f64>,
    pub(crate) entry_by_observer: HashMap<ObserverIndex, EntryId>,
    pub(crate) observer_by_entry: HashMap<EntryId, ObserverIndex>,
    /// Only meaningful for the active tree; live stays `false`.
    dirty: bool,
}

impl TreeIndex {
    fn new() -> Self {
        Self {
            tree: MTree::with_distance(EuclideanDistance),
            entry_by_observer: HashMap::new(),
            observer_by_entry: HashMap::new(),
            dirty: false,
        }
    }

    /// Active index starts dirty until the first ensure/rebuild.
    fn new_active() -> Self {
        Self {
            dirty: true,
            ..Self::new()
        }
    }

    fn clear(&mut self) {
        self.tree.clear();
        self.entry_by_observer.clear();
        self.observer_by_entry.clear();
    }

    fn size(&self) -> usize {
        self.tree.size()
    }

    fn contains(&self, obs: ObserverIndex) -> bool {
        self.entry_by_observer.contains_key(&obs)
    }

    fn entry_id(&self, obs: ObserverIndex) -> Option<EntryId> {
        self.entry_by_observer.get(&obs).copied()
    }

    fn observer_index(&self, entry: EntryId) -> Option<ObserverIndex> {
        self.observer_by_entry.get(&entry).copied()
    }

    fn count(&self, obs: ObserverIndex) -> Option<f64> {
        let entry = self.entry_by_observer.get(&obs)?;
        self.tree.get(*entry).map(|n| n.payload())
    }

    fn set_count(&mut self, obs: ObserverIndex, count: f64) -> bool {
        let Some(&entry) = self.entry_by_observer.get(&obs) else {
            return false;
        };
        self.tree.update_value(entry, count)
    }

    fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        let entry = self.entry_by_observer.get(&obs)?;
        self.tree.get(*entry).map(|n| n.key().coords().to_vec())
    }

    /// Insert under a known observer index (maps + tree).
    fn insert(
        &mut self,
        obs: ObserverIndex,
        coords: Vec<f64>,
        count: f64,
    ) -> std::result::Result<EntryId, DuplicateKey> {
        let entry_id = self.tree.insert(Point(coords), count)?;
        self.entry_by_observer.insert(obs, entry_id);
        self.observer_by_entry.insert(entry_id, obs);
        Ok(entry_id)
    }

    fn remove(&mut self, obs: ObserverIndex) -> bool {
        let Some(entry_id) = self.entry_by_observer.remove(&obs) else {
            return false;
        };
        self.observer_by_entry.remove(&entry_id);
        self.tree.erase_by_id(entry_id)
    }

    fn iter_nodes(
        &self,
    ) -> impl Iterator<Item = (ObserverIndex, &Arc<ObjectNode<Point, f64>>)> + '_ {
        self.tree.iter().filter_map(|node| {
            let obs = self.observer_by_entry.get(&node.id).copied()?;
            Some((obs, node))
        })
    }

    fn knn(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        if self.tree.size() == 0 || k_neighbors == 0 {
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
}

/// Trained batch SDO model: observer coords in the M-Tree key, counts in the tree value.
pub struct SdoModel {
    pub(crate) live: TreeIndex,
    /// When set, a second M-Tree of active observers is maintained (lazy rebuild on ensure).
    active: Option<TreeIndex>,
    pub(crate) next_observer_index: ObserverIndex,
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
            live: TreeIndex::new(),
            active: config.maintain_active_tree.then(TreeIndex::new_active),
            next_observer_index: 0,
            observers: Vec::new(),
            threshold_cache: None,
            k: config.k,
            x: config.x,
            rho: config.rho,
            n_features: config.n_features,
        }
    }

    fn tree_index(&self, kind: TreeKind) -> Option<&TreeIndex> {
        match kind {
            TreeKind::Live => Some(&self.live),
            TreeKind::Active => self.active.as_ref(),
        }
    }

    fn tree_index_mut(&mut self, kind: TreeKind) -> Option<&mut TreeIndex> {
        match kind {
            TreeKind::Live => Some(&mut self.live),
            TreeKind::Active => self.active.as_mut(),
        }
    }

    pub fn n_features(&self) -> usize {
        self.n_features
    }

    /// Whether this model maintains a second M-Tree of active observers.
    pub fn maintain_active_tree(&self) -> bool {
        self.active.is_some()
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
            self.invalidate_active_threshold();
        }
        ok
    }

    pub fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        self.live.coords(obs)
    }

    pub fn insert_observer(
        &mut self,
        coords: Vec<f64>,
        count: f64,
    ) -> std::result::Result<ObserverHandle, DuplicateKey> {
        let obs = self.next_observer_index;
        self.next_observer_index += 1;
        let entry_id = self.live.insert(obs, coords, count)?;
        self.observers.push(obs);
        self.invalidate_active_threshold();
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
        self.invalidate_active_threshold();
        true
    }

    /// All live tree entries as `(observer_index, node)` via [`MTree::iter`].
    pub fn iter_nodes(
        &self,
    ) -> impl Iterator<Item = (ObserverIndex, &Arc<ObjectNode<Point, f64>>)> + '_ {
        self.live.iter_nodes()
    }

    /// k-nearest observers on the given tree: `(ObserverIndex, distance)`.
    fn knn_on(
        &self,
        kind: TreeKind,
        point: &[f64],
        k_neighbors: usize,
    ) -> Vec<(ObserverIndex, f64)> {
        self.tree_index(kind)
            .map(|idx| idx.knn(point, k_neighbors))
            .unwrap_or_default()
    }

    /// k-nearest live observers: `(ObserverIndex, distance)`.
    pub fn knn(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        self.knn_on(TreeKind::Live, point, k_neighbors)
    }

    /// k-nearest **active** observers via the active M-Tree (after [`Self::ensure_active_threshold`]).
    ///
    /// If the active tree is not maintained, falls back to live [`Self::knn`] filtered by
    /// [`Self::is_active`].
    pub fn knn_active(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        let Some(active) = self.tree_index(TreeKind::Active) else {
            return self
                .knn_on(TreeKind::Live, point, self.live.size())
                .into_iter()
                .filter(|&(obs, _)| self.is_active(obs))
                .take(k_neighbors)
                .collect();
        };
        debug_assert!(
            !active.dirty,
            "knn_active called while active tree is dirty; call ensure_active_threshold first"
        );
        active.knn(point, k_neighbors)
    }

    /// Number of observers currently in the active M-Tree (`None` if not maintained).
    pub fn n_active_tree_observers(&self) -> Option<usize> {
        self.tree_index(TreeKind::Active).map(|a| a.size())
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
        if let Some(active) = self.tree_index_mut(TreeKind::Active) {
            active.dirty = true;
        }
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

    fn rebuild_active_tree(&mut self) {
        if self.tree_index(TreeKind::Active).is_none() {
            return;
        }

        let actives: Vec<(ObserverIndex, Vec<f64>, f64)> = self
            .observers
            .iter()
            .copied()
            .filter(|&obs| self.is_active(obs))
            .filter_map(|obs| {
                let coords = self.live.coords(obs)?;
                let count = self.live.count(obs)?;
                Some((obs, coords, count))
            })
            .collect();

        let active = self
            .tree_index_mut(TreeKind::Active)
            .expect("active tree present");
        active.clear();
        for (obs, coords, count) in actives {
            let _ = active.insert(obs, coords, count);
        }
        active.dirty = false;
    }

    /// Compute and cache the active/idle cutoff (one sort). Call before parallel scoring.
    ///
    /// When [`Self::maintain_active_tree`] is enabled, also rebuilds the active M-Tree if dirty.
    pub fn ensure_active_threshold(&mut self) {
        if self.threshold_cache.is_none() {
            self.threshold_cache = Some(self.compute_active_cutoff());
        }
        let needs_rebuild = self
            .tree_index(TreeKind::Active)
            .map(|a| a.dirty)
            .unwrap_or(false);
        if needs_rebuild {
            self.rebuild_active_tree();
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
        if !self.live.contains(obs) {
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
        assert_eq!(self.live.tree.iter().count(), self.observers.len());
        for node in self.live.tree.iter() {
            assert!(self.live.observer_by_entry.contains_key(&node.id));
        }
        if let Some(active) = self.tree_index(TreeKind::Active) {
            if !active.dirty {
                assert_eq!(active.tree.size(), active.entry_by_observer.len());
                assert_eq!(active.tree.size(), active.observer_by_entry.len());
                for (&obs, &entry) in &active.entry_by_observer {
                    assert_eq!(active.observer_by_entry.get(&entry), Some(&obs));
                    assert!(self.is_active(obs));
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn threshold_cache_is_some(&self) -> bool {
        self.threshold_cache.is_some()
    }

    #[cfg(test)]
    pub(crate) fn active_tree_is_dirty(&self) -> Option<bool> {
        self.tree_index(TreeKind::Active).map(|a| a.dirty)
    }
}
