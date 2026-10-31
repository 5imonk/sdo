use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;

use mtree::distance::EuclideanDistance;
use mtree::node::ObjectNode;
use mtree::{DuplicateKey, EntryId, KnnConfig, MTree, Point, RangeSearchConfig, SearchConfig};

/// Stabile Observer-Identität (monoton vergeben, nie wiederverwendet).
pub type ObserverIndex = usize;

/// M-Tree plus ObserverIndex ↔ EntryId maps.
pub(crate) struct TreeIndex {
    pub(crate) tree: MTree<Point, f64>,
    pub(crate) entry_by_observer: HashMap<ObserverIndex, EntryId>,
    pub(crate) observer_by_entry: HashMap<EntryId, ObserverIndex>,
}

impl TreeIndex {
    pub(crate) fn new() -> Self {
        Self {
            tree: MTree::with_distance(EuclideanDistance),
            entry_by_observer: HashMap::new(),
            observer_by_entry: HashMap::new(),
        }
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
        self.tree.get(*entry).map(|n| n.payload())
    }

    pub(crate) fn set_count(&mut self, obs: ObserverIndex, count: f64) -> bool {
        let Some(&entry) = self.entry_by_observer.get(&obs) else {
            return false;
        };
        self.tree.update_value(entry, count)
    }

    pub(crate) fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        let entry = self.entry_by_observer.get(&obs)?;
        self.tree.get(*entry).map(|n| n.key().coords().to_vec())
    }

    /// M-Tree metric between two live observers: `‖coords‖₂ + |ε_a − ε_b|`.
    ///
    /// Must match tree kNN/annulus distances. Plain Euclidean without the identity
    /// epsilons is **not** unique when two observers share coordinates.
    pub(crate) fn distance_between(&self, a: ObserverIndex, b: ObserverIndex) -> Option<f64> {
        if a == b {
            return Some(0.0);
        }
        let entry_a = self.entry_by_observer.get(&a)?;
        let entry_b = self.entry_by_observer.get(&b)?;
        let node_a = self.tree.get(*entry_a)?;
        let node_b = self.tree.get(*entry_b)?;
        let base = EuclideanDistance::distance_slice(node_a.key().coords(), node_b.key().coords());
        Some(base + (node_a.epsilon() - node_b.epsilon()).abs())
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

    pub(crate) fn iter_nodes(
        &self,
    ) -> impl Iterator<Item = (ObserverIndex, &Arc<ObjectNode<Point, f64>>)> + '_ {
        self.tree.iter().filter_map(|node| {
            let obs = self.observer_by_entry.get(&node.id).copied()?;
            Some((obs, node))
        })
    }

    pub(crate) fn knn(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        if self.tree.size() == 0 || k_neighbors == 0 {
            return Vec::new();
        }
        let needle = Point(point.to_vec());
        let k_neighbors = k_neighbors.min(self.tree.size());
        self.tree
            .knn_search(&needle, k_neighbors, ())
            .into_iter()
            .filter_map(|(node, d)| {
                let obs = self.observer_by_entry.get(&node.id).copied()?;
                Some((obs, d))
            })
            .collect()
    }

    /// k-NN that continues until `k_neighbors` hits pass `is_active`.
    pub(crate) fn knn_filtered(
        &self,
        point: &[f64],
        k_neighbors: usize,
        is_active: impl Fn(EntryId, &f64) -> bool,
    ) -> Vec<(ObserverIndex, f64)> {
        if self.tree.size() == 0 || k_neighbors == 0 {
            return Vec::new();
        }
        let needle = Point(point.to_vec());
        let k_neighbors = k_neighbors.min(self.tree.size());
        self.tree
            .knn_search(
                &needle,
                k_neighbors,
                KnnConfig::new().with_active(is_active),
            )
            .into_iter()
            .filter_map(|(node, d)| {
                let obs = self.observer_by_entry.get(&node.id).copied()?;
                Some((obs, d))
            })
            .collect()
    }

    fn map_knn_hits(
        &self,
        hits: Vec<(Arc<ObjectNode<Point, f64>>, f64)>,
    ) -> Vec<(ObserverIndex, f64)> {
        hits.into_iter()
            .filter_map(|(node, d)| {
                let obs = self.observer_by_entry.get(&node.id).copied()?;
                Some((obs, d))
            })
            .collect()
    }

    /// k-NN from a stored observer. `None` if `obs` is not in the tree.
    pub(crate) fn knn_from_entry(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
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
    ///
    /// Continues until `k_neighbors` hits pass `is_active`. If `include_inactive`,
    /// inactive neighbors inside that radius are returned as well.
    /// `min_radius` / `max_radius` restrict to `min < dist ≤ max` (M-Tree annulus);
    /// `None` is 0 / ∞.
    pub(crate) fn knn_filtered_from_entry(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
        include_inactive: bool,
        min_radius: Option<f64>,
        max_radius: Option<f64>,
        is_active: impl Fn(EntryId, &f64) -> bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        let entry = self.entry_id(obs)?;
        if k_neighbors == 0 {
            return Some(Vec::new());
        }
        let mut cfg = KnnConfig::new()
            .with_active(is_active)
            .include_inactive(include_inactive);
        if let Some(r) = min_radius {
            cfg = cfg.min_radius(r);
        }
        if let Some(r) = max_radius {
            cfg = cfg.max_radius(r);
        }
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
        let entry = self.entry_id(obs)?;
        let node = self.tree.get(entry)?;
        let needle = node.key().clone();
        let self_id = entry;
        let hits: Vec<(ObserverIndex, f64)> = if let Some(min_r) = min_radius {
            self.tree
                .search(&needle, SearchConfig::new(min_r, max_radius))
                .filter_map(|(hit, d)| {
                    if hit.id == self_id {
                        return None;
                    }
                    let idx = self.observer_by_entry.get(&hit.id).copied()?;
                    Some((idx, d))
                })
                .collect()
        } else {
            self.tree
                .range_search(&needle, RangeSearchConfig::new(max_radius))
                .filter_map(|(hit, d)| {
                    if hit.id == self_id {
                        return None;
                    }
                    let idx = self.observer_by_entry.get(&hit.id).copied()?;
                    Some((idx, d))
                })
                .collect()
        };
        Some(hits)
    }
}
