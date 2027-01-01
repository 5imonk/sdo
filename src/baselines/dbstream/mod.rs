// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! DBSTREAM: leaders with a fading weight, a shared-density graph, and connected components.
//!
//! The center steps toward a point by a Gaussian of bandwidth `clustering_threshold / 3`.
//! If that step would leave two updated leaders closer than the threshold, both centers
//! stay where they were. The weight and the shared density still count the point.
//! Cleanup removes a leader whose faded weight is below `2^(-λ · cleanup_interval)`,
//! which is the memory rule, not `minimum_weight`. `minimum_weight` only decides which
//! leaders are strong enough to form a macro cluster.

mod graph;
mod micro;

use std::collections::{HashMap, VecDeque};

use crate::baselines::distance::euclidean;
use crate::baselines::StreamCluster;

use graph::DensityGraph;
use micro::{exp2, gaussian_step, move_toward, MicroCluster};

pub struct DbStream {
    clustering_threshold: f64,
    fading_factor: f64,
    cleanup_interval: u64,
    intersection_factor: f64,
    minimum_weight: f64,
    time: u64,
    micros: Vec<MicroCluster>,
    graph: DensityGraph,
}

impl DbStream {
    pub fn new(
        clustering_threshold: f64,
        fading_factor: f64,
        cleanup_interval: u64,
        intersection_factor: f64,
        minimum_weight: f64,
    ) -> Self {
        Self {
            clustering_threshold,
            fading_factor,
            cleanup_interval,
            intersection_factor,
            minimum_weight,
            time: 0,
            micros: Vec::new(),
            graph: DensityGraph::default(),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn microclusters(&self) -> &[MicroCluster] {
        &self.micros
    }

    fn next_id(&self) -> u64 {
        self.micros
            .iter()
            .map(|mc| mc.id)
            .max()
            .map(|id| id + 1)
            .unwrap_or(0)
    }

    fn learn_at(&mut self, x: &[f64]) {
        let t = self.time;
        let neighbors = self.neighbor_indexes(x);
        if neighbors.is_empty() {
            self.micros.push(MicroCluster::spawn(self.next_id(), x, t));
        } else {
            let previous: Vec<Vec<f64>> = neighbors
                .iter()
                .map(|&idx| self.micros[idx].center.clone())
                .collect();
            let ids: Vec<u64> = neighbors.iter().map(|&idx| self.micros[idx].id).collect();
            for (slot, &idx) in neighbors.iter().enumerate() {
                let distance = euclidean(&previous[slot], x);
                let step = gaussian_step(distance, self.clustering_threshold);
                let mc = &mut self.micros[idx];
                mc.add_weight(t, self.fading_factor);
                move_toward(&mut mc.center, x, step);
            }
            self.graph.touch(&ids, t, self.fading_factor);
            self.restore_collapsed(&neighbors, &previous);
        }
        self.time = t + 1;
        if self.cleanup_interval > 0 && self.time % self.cleanup_interval == 0 {
            self.cleanup();
        }
    }

    fn neighbor_indexes(&self, x: &[f64]) -> Vec<usize> {
        self.micros
            .iter()
            .enumerate()
            .filter(|(_, mc)| euclidean(&mc.center, x) < self.clustering_threshold)
            .map(|(idx, _)| idx)
            .collect()
    }

    fn restore_collapsed(&mut self, neighbors: &[usize], previous: &[Vec<f64>]) {
        let n = neighbors.len();
        for a in 0..n {
            for b in (a + 1)..n {
                let left = neighbors[a];
                let right = neighbors[b];
                if euclidean(&self.micros[left].center, &self.micros[right].center)
                    < self.clustering_threshold
                {
                    self.micros[left].center = previous[a].clone();
                    self.micros[right].center = previous[b].clone();
                }
            }
        }
    }

    fn cleanup(&mut self) {
        let t = self.time;
        let weak_limit = exp2(-self.fading_factor * self.cleanup_interval as f64);
        let weak: Vec<u64> = self
            .micros
            .iter()
            .filter(|mc| {
                let decay = exp2(-self.fading_factor * (t - mc.last_update) as f64);
                mc.weight * decay < weak_limit
            })
            .map(|mc| mc.id)
            .collect();
        for id in weak {
            self.micros.retain(|mc| mc.id != id);
            self.graph.forget_cluster(id);
        }
        let edge_limit = self.intersection_factor * weak_limit;
        self.graph.weaken(t, self.fading_factor, edge_limit);
    }

    fn macro_centers(&self) -> Vec<Vec<f64>> {
        if self.micros.is_empty() {
            return Vec::new();
        }
        let weight_of = |id: u64| {
            self.micros
                .iter()
                .find(|mc| mc.id == id)
                .map(|mc| mc.weight)
        };
        let arcs = self
            .graph
            .strong_arcs(weight_of, self.minimum_weight, self.intersection_factor);
        let positions: HashMap<u64, usize> = self
            .micros
            .iter()
            .enumerate()
            .map(|(idx, mc)| (mc.id, idx))
            .collect();
        let mut labels = vec![None; self.micros.len()];
        let mut count: i64 = -1;
        for index in 0..self.micros.len() {
            if labels[index].is_some() {
                continue;
            }
            if self.micros[index].weight < self.minimum_weight {
                continue;
            }
            count += 1;
            labels[index] = Some(count);
            let id = self.micros[index].id;
            let Some(start) = arcs.get(&id) else {
                continue;
            };
            let mut seed: VecDeque<u64> = start.iter().copied().collect();
            while let Some(&front) = seed.front() {
                let Some(&front_index) = positions.get(&front) else {
                    seed.pop_front();
                    continue;
                };
                if labels[front_index].is_some() {
                    seed.pop_front();
                    continue;
                }
                labels[front_index] = Some(count);
                if let Some(further) = arcs.get(&front) {
                    for &next in further {
                        if let Some(&next_index) = positions.get(&next) {
                            if labels[next_index].is_none() {
                                seed.push_back(next);
                            }
                        }
                    }
                }
            }
        }
        if count < 0 {
            return Vec::new();
        }
        let mut centers = Vec::new();
        for label in 0..=count {
            let mut acc = vec![0.0; self.micros[0].center.len()];
            let mut mass = 0.0;
            for (idx, mc) in self.micros.iter().enumerate() {
                if labels[idx] != Some(label) {
                    continue;
                }
                mass += mc.weight;
                for (slot, &coord) in mc.center.iter().enumerate() {
                    acc[slot] += coord * mc.weight;
                }
            }
            if mass > 0.0 {
                for coord in &mut acc {
                    *coord /= mass;
                }
            }
            centers.push(acc);
        }
        centers
    }
}

impl StreamCluster for DbStream {
    fn learn_one(&mut self, x: &[f64]) {
        self.learn_at(x);
    }

    fn learn_at(&mut self, x: &[f64], time: f64) {
        self.time = time.max(0.0).round() as u64;
        self.learn_at(x);
    }

    fn predict_one(&self, x: &[f64]) -> i64 {
        let centers = self.macro_centers();
        if centers.is_empty() {
            return crate::baselines::BASELINE_UNASSIGNED;
        }
        let mut best = 0i64;
        let mut best_distance = f64::INFINITY;
        for (label, center) in centers.iter().enumerate() {
            let distance = euclidean(center, x);
            if distance < best_distance {
                best_distance = distance;
                best = label as i64;
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baselines::{assert_close, fixture, json_f64, json_points};

    #[test]
    fn matches_oracle() {
        for name in ["dbstream/two_blobs.json", "dbstream/fade_cleanup.json"] {
            let doc = fixture(name);
            let params = &doc["params"];
            let mut model = DbStream::new(
                json_f64(&params["clustering_threshold"]),
                json_f64(&params["fading_factor"]),
                json_f64(&params["cleanup_interval"]) as u64,
                json_f64(&params["intersection_factor"]),
                json_f64(&params["minimum_weight"]),
            );
            let points = json_points(&doc["points"]);
            let labels = doc["labels"].as_array().unwrap();
            for (i, x) in points.iter().enumerate() {
                let predicted = model.predict_one(x);
                let predicted = if predicted == crate::baselines::BASELINE_UNASSIGNED {
                    0
                } else {
                    predicted
                };
                let expected = labels[i].as_i64().unwrap();
                assert_eq!(predicted, expected, "{name} label at {i}");
                model.learn_one(x);
            }
            let expected_mcs = doc["microclusters"].as_array().unwrap();
            assert_eq!(
                model.microclusters().len(),
                expected_mcs.len(),
                "{name} microcluster count"
            );
            for (got, expected) in model.microclusters().iter().zip(expected_mcs) {
                assert_eq!(got.id, expected["id"].as_u64().unwrap(), "{name} id");
                assert_close(got.weight, json_f64(&expected["weight"]));
                let center = expected["center"].as_array().unwrap();
                for (got_c, expected_c) in got.center.iter().zip(center) {
                    assert_close(*got_c, json_f64(expected_c));
                }
            }
        }
    }
}
