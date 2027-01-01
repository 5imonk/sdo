// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/// One DBSTREAM leader: a center, a faded weight, and the time of the last edit.
#[derive(Clone, Debug)]
pub struct MicroCluster {
    pub id: u64,
    pub center: Vec<f64>,
    pub weight: f64,
    pub last_update: u64,
}

impl MicroCluster {
    pub fn spawn(id: u64, x: &[f64], t: u64) -> Self {
        Self {
            id,
            center: x.to_vec(),
            weight: 1.0,
            last_update: t,
        }
    }

    /// Fade the stored weight to `t` and count the new point.
    /// The center is moved by the caller, after a possible collapse check.
    pub fn add_weight(&mut self, t: u64, fading: f64) {
        let dt = (t - self.last_update) as f64;
        self.weight = self.weight * exp2(-fading * dt) + 1.0;
        self.last_update = t;
    }
}

pub fn exp2(x: f64) -> f64 {
    f64::exp2(x)
}

/// Gaussian neighborhood of bandwidth `threshold / 3`.
/// The same factor is applied to every coordinate.
pub fn gaussian_step(distance: f64, threshold: f64) -> f64 {
    let sigma = threshold / 3.0;
    let q = distance / sigma;
    (-0.5 * q * q).exp()
}

pub fn move_toward(center: &mut [f64], x: &[f64], step: f64) {
    for (c, &xv) in center.iter_mut().zip(x) {
        *c += step * (xv - *c);
    }
}
