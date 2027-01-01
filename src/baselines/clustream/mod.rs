// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! CluStream without the pyramidal time frame.
//!
//! Micro-clusters are clustering-feature vectors with a timestamp mean and variance.
//! When a point does not fit, the least relevant micro-cluster is replaced, or the two
//! closest are merged and the freed slot takes the point. Every `time_gap` steps a fresh
//! k-means is fit to the current centers. There is no snapshot pyramid.

mod kmeans;
mod micro;

use crate::baselines::distance::euclidean;
use crate::baselines::StreamCluster;

use kmeans::KMeans;
use micro::MicroCluster;

pub struct CluStream {
    n_macro: usize,
    max_micro: usize,
    r_factor: f64,
    time_window: i64,
    time_gap: i64,
    halflife: f64,
    mu: f64,
    sigma: f64,
    seed: u64,
    timestamp: i64,
    initialized: bool,
    micros: Vec<MicroCluster>,
    kmeans: Option<KMeans>,
}

impl CluStream {
    pub fn new(
        n_macro_clusters: usize,
        max_micro_clusters: usize,
        micro_cluster_r_factor: f64,
        time_window: i64,
        time_gap: i64,
        seed: u64,
        halflife: f64,
        mu: f64,
        sigma: f64,
    ) -> Self {
        Self {
            n_macro: n_macro_clusters,
            max_micro: max_micro_clusters,
            r_factor: micro_cluster_r_factor,
            time_window,
            time_gap,
            halflife,
            mu,
            sigma,
            seed,
            timestamp: -1,
            initialized: false,
            micros: Vec::new(),
            kmeans: None,
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn centers(&self) -> Vec<Vec<f64>> {
        self.micros.iter().map(MicroCluster::center).collect()
    }

    fn absorb_or_make_room(&mut self, x: &[f64]) {
        let (closest, distance) = self.closest(x);
        let radius = if self.micros[closest].weight() == 1.0 {
            self.nearest_other_center(closest)
        } else {
            self.micros[closest].radius(self.r_factor)
        };
        if distance < radius {
            self.micros[closest].insert(x, self.timestamp as f64);
        } else {
            self.make_room(x);
        }
    }

    fn closest(&self, x: &[f64]) -> (usize, f64) {
        let mut best = 0usize;
        let mut best_distance = f64::INFINITY;
        for (idx, mc) in self.micros.iter().enumerate() {
            let distance = euclidean(&mc.center(), x);
            if distance < best_distance {
                best_distance = distance;
                best = idx;
            }
        }
        (best, best_distance)
    }

    fn nearest_other_center(&self, index: usize) -> f64 {
        let center = self.micros[index].center();
        let mut radius = f64::INFINITY;
        for (other, mc) in self.micros.iter().enumerate() {
            if other == index {
                continue;
            }
            radius = radius.min(euclidean(&mc.center(), &center));
        }
        radius
    }

    fn make_room(&mut self, x: &[f64]) {
        let threshold = self.timestamp - self.time_window;
        let max_micro = self.max_micro as f64;
        if let Some(index) = self
            .micros
            .iter()
            .position(|mc| mc.relevance(max_micro) < threshold as f64)
        {
            self.micros[index] = MicroCluster::spawn(x, self.timestamp as f64);
            return;
        }
        let mut best_a = 0usize;
        let mut best_b = 0usize;
        let mut best_distance = f64::INFINITY;
        let centers: Vec<Vec<f64>> = self.micros.iter().map(MicroCluster::center).collect();
        for a in 0..centers.len() {
            for b in 0..a {
                let distance = euclidean(&centers[a], &centers[b]);
                if distance < best_distance {
                    best_distance = distance;
                    best_a = a;
                    best_b = b;
                }
            }
        }
        let absorbed = self.micros[best_b].clone();
        self.micros[best_a].merge(&absorbed);
        self.micros[best_b] = MicroCluster::spawn(x, self.timestamp as f64);
    }

    fn refit_macro(&mut self) {
        let mut kmeans = KMeans::new(self.n_macro, self.halflife, self.mu, self.sigma, self.seed);
        for mc in &self.micros {
            kmeans.learn_one(&mc.center());
        }
        self.kmeans = Some(kmeans);
    }
}

impl StreamCluster for CluStream {
    fn learn_one(&mut self, x: &[f64]) {
        self.timestamp += 1;
        self.learn_body(x);
    }

    fn learn_at(&mut self, x: &[f64], time: f64) {
        self.timestamp = time.max(0.0).round() as i64;
        self.learn_body(x);
    }

    fn predict_one(&self, x: &[f64]) -> i64 {
        let Some(kmeans) = &self.kmeans else {
            return crate::baselines::BASELINE_UNASSIGNED;
        };
        if self.micros.is_empty() {
            return crate::baselines::BASELINE_UNASSIGNED;
        }
        let (index, _) = self.closest(x);
        kmeans.predict_one(&self.micros[index].center())
    }
}

impl CluStream {
    fn learn_body(&mut self, x: &[f64]) {
        if !self.initialized {
            let stamp = (self.max_micro as i64 - 1) as f64;
            self.micros.push(MicroCluster::spawn(x, stamp));
            if self.micros.len() == self.max_micro {
                self.initialized = true;
            }
            return;
        }
        self.absorb_or_make_room(x);
        if self.time_gap > 0 && self.timestamp % self.time_gap == self.time_gap - 1 {
            self.refit_macro();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baselines::{assert_close, fixture, json_f64, json_points};

    #[test]
    fn matches_oracle() {
        let doc = fixture("clustream/blobs.json");
        let params = &doc["params"];
        let mut model = CluStream::new(
            json_f64(&params["n_macro_clusters"]) as usize,
            json_f64(&params["max_micro_clusters"]) as usize,
            json_f64(&params["micro_cluster_r_factor"]),
            json_f64(&params["time_window"]) as i64,
            json_f64(&params["time_gap"]) as i64,
            json_f64(&params["seed"]) as u64,
            json_f64(&params["halflife"]),
            0.0,
            1.0,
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
            assert_eq!(predicted, expected, "clustream label at {i}");
            model.learn_one(x);
        }
        let expected = doc["microclusters"].as_array().unwrap();
        let got = model.centers();
        assert_eq!(got.len(), expected.len());
        for (center, row) in got.iter().zip(expected) {
            for (coord, expected_coord) in center.iter().zip(row.as_array().unwrap()) {
                assert_close(*coord, json_f64(expected_coord));
            }
        }
    }
}
