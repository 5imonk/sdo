// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! DenStream in the form exercised by the reference oracle.
//!
//! Time advances by one only every `stream_speed` points, and it starts at `-1`.
//! The initial density pass keeps a point that has more than `mu` neighbors inside `ε`;
//! it does not walk neighbors of neighbors. A potential leader is removed when its
//! decayed weight falls below `βμ`. An outlier leader uses the paper's `ξ` bound.

mod dbscan;
mod micro;

use crate::baselines::distance::euclidean;
use crate::baselines::StreamCluster;

use dbscan::{initial_clusters, offline_label};
use micro::MicroCluster;

pub struct DenStream {
    decaying: f64,
    beta: f64,
    mu: f64,
    epsilon: f64,
    n_samples_init: usize,
    stream_speed: usize,
    time_period: i64,
    timestamp: i64,
    n_seen: usize,
    initialized: bool,
    buffer: Vec<Vec<f64>>,
    potential: Vec<MicroCluster>,
    outlier: Vec<MicroCluster>,
}

impl DenStream {
    pub fn try_new(
        decaying_factor: f64,
        beta: f64,
        mu: f64,
        epsilon: f64,
        n_samples_init: usize,
        stream_speed: usize,
    ) -> Result<Self, &'static str> {
        if decaying_factor == 0.0 {
            return Err("decaying_factor must not be 0");
        }
        if !(0.0 < beta && beta <= 1.0) {
            return Err("beta must lie in (0, 1]");
        }
        if mu * beta <= 1.0 {
            return Err("beta * mu must be greater than 1");
        }
        if n_samples_init == 0 || stream_speed == 0 {
            return Err("n_samples_init and stream_speed must be at least 1");
        }
        let ratio = (mu * beta) / (mu * beta - 1.0);
        let time_period = ((1.0 / decaying_factor) * ratio.ln()).ceil() as i64;
        Ok(Self {
            decaying: decaying_factor,
            beta,
            mu,
            epsilon,
            n_samples_init,
            stream_speed,
            time_period,
            timestamp: -1,
            n_seen: 0,
            initialized: false,
            buffer: Vec::new(),
            potential: Vec::new(),
            outlier: Vec::new(),
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn potential(&self) -> &[MicroCluster] {
        &self.potential
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn outlier(&self) -> &[MicroCluster] {
        &self.outlier
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn timestamp(&self) -> i64 {
        self.timestamp
    }

    fn merge(&mut self, x: &[f64]) {
        if let Some(idx) = closest(&self.potential, x) {
            if self.potential[idx].radius_with(x) <= self.epsilon {
                self.potential[idx].insert(x, self.timestamp);
                return;
            }
        }
        if let Some(idx) = closest(&self.outlier, x) {
            if self.outlier[idx].radius_with(x) <= self.epsilon {
                self.outlier[idx].insert(x, self.timestamp);
                if self.outlier[idx].weight(self.timestamp) > self.mu * self.beta {
                    let promoted = self.outlier.remove(idx);
                    self.potential.push(promoted);
                }
            } else {
                self.outlier
                    .push(MicroCluster::new(x, self.timestamp, self.decaying));
            }
            return;
        }
        self.outlier
            .push(MicroCluster::new(x, self.timestamp, self.decaying));
    }

    fn prune(&mut self) {
        let t = self.timestamp;
        let potential_floor = self.mu * self.beta;
        self.potential.retain(|mc| mc.weight(t) >= potential_floor);
        let lambda = self.decaying;
        let period = self.time_period;
        self.outlier
            .retain(|mc| mc.weight(t) >= xi(mc.creation(), t, lambda, period));
    }
}

fn closest(clusters: &[MicroCluster], x: &[f64]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (idx, cluster) in clusters.iter().enumerate() {
        let distance = euclidean(&cluster.center(), x);
        if best.map(|(_, so_far)| distance < so_far).unwrap_or(true) {
            best = Some((idx, distance));
        }
    }
    best.map(|(idx, _)| idx)
}

fn xi(creation: i64, timestamp: i64, lambda: f64, period: i64) -> f64 {
    let num = f64::exp2(-lambda * (timestamp - creation + period) as f64) - 1.0;
    let den = f64::exp2(-lambda * period as f64) - 1.0;
    num / den
}

impl StreamCluster for DenStream {
    fn learn_one(&mut self, x: &[f64]) {
        self.n_seen += 1;
        if self.n_seen % self.stream_speed == 0 {
            self.timestamp += 1;
        }
        self.learn_body(x);
    }

    fn learn_at(&mut self, x: &[f64], time: f64) {
        self.n_seen += 1;
        let clock = time.max(0.0).round() as i64;
        self.timestamp = if self.stream_speed <= 1 {
            clock
        } else {
            (clock / self.stream_speed as i64).max(0)
        };
        self.learn_body(x);
    }

    fn predict_one(&self, x: &[f64]) -> i64 {
        if !self.initialized {
            return crate::baselines::BASELINE_UNASSIGNED;
        }
        let label = offline_label(&self.potential, self.epsilon, self.mu, self.timestamp, x);
        if label < 0 {
            crate::baselines::BASELINE_UNASSIGNED
        } else {
            label
        }
    }
}

impl DenStream {
    fn learn_body(&mut self, x: &[f64]) {
        if !self.initialized {
            self.buffer.push(x.to_vec());
            if self.buffer.len() == self.n_samples_init {
                self.potential = initial_clusters(
                    &self.buffer,
                    self.epsilon,
                    self.mu,
                    self.timestamp,
                    self.decaying,
                );
                self.initialized = true;
                self.buffer.clear();
            }
            return;
        }
        self.merge(x);
        if self.timestamp > 0 && self.time_period > 0 && self.timestamp % self.time_period == 0 {
            self.prune();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baselines::{assert_close, fixture, json_f64, json_points};

    #[test]
    fn matches_oracle() {
        let doc = fixture("denstream/blobs.json");
        let params = &doc["params"];
        let mut model = DenStream::try_new(
            json_f64(&params["decaying_factor"]),
            json_f64(&params["beta"]),
            json_f64(&params["mu"]),
            json_f64(&params["epsilon"]),
            json_f64(&params["n_samples_init"]) as usize,
            json_f64(&params["stream_speed"]) as usize,
        )
        .unwrap();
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
            assert_eq!(predicted, expected, "denstream label at {i}");
            model.learn_one(x);
        }
        assert_group(
            "potential",
            model.potential(),
            &doc["potential"],
            model.timestamp(),
        );
        assert_group(
            "outlier",
            model.outlier(),
            &doc["outlier"],
            model.timestamp(),
        );
    }

    fn assert_group(
        name: &str,
        got: &[MicroCluster],
        expected: &serde_json::Value,
        timestamp: i64,
    ) {
        let expected = expected.as_array().unwrap();
        assert_eq!(got.len(), expected.len(), "{name} count");
        for (mc, row) in got.iter().zip(expected) {
            assert_close(mc.n(), json_f64(&row["n"]));
            assert_close(mc.weight(timestamp), json_f64(&row["weight"]));
            for (coord, expected_coord) in mc.center().iter().zip(row["center"].as_array().unwrap())
            {
                assert_close(*coord, json_f64(expected_coord));
            }
        }
    }
}
