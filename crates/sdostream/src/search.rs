use std::cmp::Ordering;
use std::collections::BinaryHeap;

pub use sdo::search::{active_fraction, candidate_k, candidate_k_from, median_active_count};

/// Max-heap entry: largest distance at top; tie-break by larger index (dSalmon heap cmp).
#[derive(Clone, Copy)]
pub(crate) struct NearestEntry {
    pub(crate) distance: f64,
    pub(crate) orig_index: usize,
}

impl Eq for NearestEntry {}

impl PartialEq for NearestEntry {
    fn eq(&self, other: &Self) -> bool {
        self.distance == other.distance && self.orig_index == other.orig_index
    }
}

impl Ord for NearestEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.distance
            .partial_cmp(&other.distance)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.orig_index.cmp(&other.orig_index))
    }
}

impl PartialOrd for NearestEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(crate) fn push_nearest(
    heap: &mut BinaryHeap<NearestEntry>,
    distance: f64,
    orig_index: usize,
    x: usize,
) {
    if heap.len() < x {
        heap.push(NearestEntry {
            distance,
            orig_index,
        });
        return;
    }
    if let Some(top) = heap.peek() {
        let replace = distance < top.distance
            || (distance == top.distance && orig_index < top.orig_index);
        if replace {
            heap.pop();
            heap.push(NearestEntry {
                distance,
                orig_index,
            });
        }
    }
}
