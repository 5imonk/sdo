// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/// DenStream summary. The point count `n` is not faded into itself on insert.
/// The decay `2^(-λ Δt)` is applied only when the weight or the promotion test is read.
/// The center and the radius cancel that factor, so they depend on the raw sums.
#[derive(Clone, Debug)]
pub struct MicroCluster {
    n: f64,
    linear: Vec<f64>,
    square: Vec<f64>,
    last_edit: i64,
    creation: i64,
    decaying: f64,
}

impl MicroCluster {
    pub fn new(x: &[f64], timestamp: i64, decaying: f64) -> Self {
        Self {
            n: 1.0,
            linear: x.to_vec(),
            square: x.iter().map(|v| v * v).collect(),
            last_edit: timestamp,
            creation: timestamp,
            decaying,
        }
    }

    pub fn n(&self) -> f64 {
        self.n
    }

    pub fn center(&self) -> Vec<f64> {
        let inv = 1.0 / self.n;
        self.linear.iter().map(|v| v * inv).collect()
    }

    pub fn weight(&self, timestamp: i64) -> f64 {
        let dt = (timestamp - self.last_edit) as f64;
        self.n * f64::exp2(-self.decaying * dt)
    }

    pub fn radius(&self) -> f64 {
        spread(&self.linear, &self.square, self.n)
    }

    /// Radius the cluster would have if `x` were inserted, without changing this cluster.
    pub fn radius_with(&self, x: &[f64]) -> f64 {
        let mut linear = self.linear.clone();
        let mut square = self.square.clone();
        for (i, &v) in x.iter().enumerate() {
            linear[i] += v;
            square[i] += v * v;
        }
        spread(&linear, &square, self.n + 1.0)
    }

    pub fn insert(&mut self, x: &[f64], timestamp: i64) {
        self.n += 1.0;
        self.last_edit = timestamp;
        for (i, &v) in x.iter().enumerate() {
            self.linear[i] += v;
            self.square[i] += v * v;
        }
    }

    pub fn creation(&self) -> i64 {
        self.creation
    }
}

fn spread(linear: &[f64], square: &[f64], n: f64) -> f64 {
    let inv = 1.0 / n;
    let mut sum_linear_sq = 0.0;
    let mut sum_square = 0.0;
    for (ls, ss) in linear.iter().zip(square) {
        sum_linear_sq += ls * ls;
        sum_square += ss;
    }
    let diff = sum_square * inv - sum_linear_sq * inv * inv;
    diff.max(0.0).sqrt()
}
