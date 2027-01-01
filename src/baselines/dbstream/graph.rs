// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use std::collections::BTreeMap;

use super::micro::exp2;

/// Shared density between two leaders. The key is always `(lo, hi)` with `lo < hi`.
#[derive(Clone, Debug)]
struct Edge {
    shared: f64,
    updated: u64,
}

/// Undirected shared-density graph. Reclustering reads the stored weights; it does not fade them.
#[derive(Clone, Debug, Default)]
pub struct DensityGraph {
    edges: BTreeMap<(u64, u64), Edge>,
}

impl DensityGraph {
    pub fn touch(&mut self, ids: &[u64], t: u64, fading: f64) {
        for &i in ids {
            for &j in ids {
                if j <= i {
                    continue;
                }
                let edge = self.edges.entry((i, j)).or_insert(Edge {
                    shared: 0.0,
                    updated: t,
                });
                let dt = (t - edge.updated) as f64;
                edge.shared = edge.shared * exp2(-fading * dt) + 1.0;
                edge.updated = t;
            }
        }
    }

    pub fn forget_cluster(&mut self, id: u64) {
        self.edges.retain(|&(i, j), _| i != id && j != id);
    }

    /// Drop shared-density entries that have faded below `limit`.
    pub fn weaken(&mut self, t: u64, fading: f64, limit: f64) {
        for edge in self.edges.values_mut() {
            let decay = exp2(-fading * (t - edge.updated) as f64);
            if edge.shared * decay < limit {
                edge.shared = 0.0;
                edge.updated = 0;
            }
        }
    }

    /// Outgoing edges `i -> j` with `j > i` whose shared density exceeds the intersection factor.
    /// A leader is strong only when its stored weight is strictly above `minimum_weight`.
    pub fn strong_arcs(
        &self,
        weight_of: impl Fn(u64) -> Option<f64>,
        minimum_weight: f64,
        intersection: f64,
    ) -> BTreeMap<u64, Vec<u64>> {
        let mut arcs: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (&(i, j), edge) in &self.edges {
            let (Some(wi), Some(wj)) = (weight_of(i), weight_of(j)) else {
                continue;
            };
            if wi <= minimum_weight || wj <= minimum_weight {
                continue;
            }
            let value = edge.shared / ((wi + wj) / 2.0);
            if value > intersection {
                arcs.entry(i).or_default().push(j);
            }
        }
        arcs
    }
}
