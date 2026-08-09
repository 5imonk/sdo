use std::collections::HashMap;
use std::sync::Arc;

use mtree::distance::EuclideanDistance;
use mtree::node::ObjectNode;
use mtree::{DuplicateKey, EntryId, MTree, Point};

/// Stabile Observer-Identität (monoton vergeben, nie wiederverwendet).
pub type ObserverIndex = usize;

/// Which observer tree(s) [`crate::model::SdoModel`] maintains, and how to sync the active one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ActiveTreeStrategy {
    /// Only the live observer M-Tree.
    #[default]
    Live,
    /// Maintain an active M-Tree; sync via insert/remove deltas.
    Active,
    /// Maintain an active M-Tree; sync via clear + full re-insert.
    ActiveFullRebuild,
}

impl ActiveTreeStrategy {
    /// Whether a second M-Tree of SDO-active observers is maintained.
    pub fn maintains_active_tree(self) -> bool {
        match self {
            Self::Live => false,
            Self::Active | Self::ActiveFullRebuild => true,
        }
    }
}

/// M-Tree plus ObserverIndex ↔ EntryId maps (shared by live and active indexes).
pub(crate) struct TreeIndex {
    pub(crate) tree: MTree<Point, f64>,
    pub(crate) entry_by_observer: HashMap<ObserverIndex, EntryId>,
    pub(crate) observer_by_entry: HashMap<EntryId, ObserverIndex>,
    /// Only meaningful for the active tree; live stays `false`.
    pub(crate) dirty: bool,
}

impl TreeIndex {
    pub(crate) fn new(dirty: bool) -> Self {
        Self {
            tree: MTree::with_distance(EuclideanDistance),
            entry_by_observer: HashMap::new(),
            observer_by_entry: HashMap::new(),
            dirty,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.tree.clear();
        self.entry_by_observer.clear();
        self.observer_by_entry.clear();
    }

    pub(crate) fn size(&self) -> usize {
        self.tree.size()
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

    /// Insert under a known observer index (maps + tree).
    pub(crate) fn insert(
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
            .knn_search(&needle, k_neighbors)
            .into_iter()
            .filter_map(|(node, d)| {
                let obs = self.observer_by_entry.get(&node.id).copied()?;
                Some((obs, d))
            })
            .collect()
    }
}
