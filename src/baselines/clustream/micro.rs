// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

/// Sample mean and the sum of squared deviations (`M2`).
/// The reported variance divides by `n - 1`.
#[derive(Clone, Debug)]
pub struct Running {
    n: f64,
    mean: f64,
    m2: f64,
}

impl Running {
    pub fn new() -> Self {
        Self {
            n: 0.0,
            mean: 0.0,
            m2: 0.0,
        }
    }

    pub fn n(&self) -> f64 {
        self.n
    }

    pub fn mean(&self) -> f64 {
        self.mean
    }

    pub fn variance(&self) -> f64 {
        if self.n < 2.0 {
            0.0
        } else {
            self.m2 / (self.n - 1.0)
        }
    }

    pub fn push(&mut self, value: f64) {
        self.n += 1.0;
        let delta = value - self.mean;
        self.mean += delta / self.n;
        let delta2 = value - self.mean;
        self.m2 += delta * delta2;
    }

    pub fn merge(&mut self, other: &Running) {
        if other.n == 0.0 {
            return;
        }
        if self.n == 0.0 {
            *self = other.clone();
            return;
        }
        let n = self.n + other.n;
        let delta = other.mean - self.mean;
        self.m2 += other.m2 + delta * delta * self.n * other.n / n;
        self.mean += delta * other.n / n;
        self.n = n;
    }
}

#[derive(Clone, Debug)]
pub struct MicroCluster {
    dims: Vec<Running>,
    time: Running,
}

impl MicroCluster {
    pub fn spawn(x: &[f64], timestamp: f64) -> Self {
        let mut dims: Vec<Running> = (0..x.len()).map(|_| Running::new()).collect();
        for (dim, &value) in dims.iter_mut().zip(x) {
            dim.push(value);
        }
        let mut time = Running::new();
        time.push(timestamp);
        Self { dims, time }
    }

    pub fn weight(&self) -> f64 {
        self.time.n()
    }

    pub fn center(&self) -> Vec<f64> {
        self.dims.iter().map(Running::mean).collect()
    }

    pub fn insert(&mut self, x: &[f64], timestamp: f64) {
        self.time.push(timestamp);
        for (dim, &value) in self.dims.iter_mut().zip(x) {
            dim.push(value);
        }
    }

    pub fn merge(&mut self, other: &MicroCluster) {
        self.time.merge(&other.time);
        for (dim, other_dim) in self.dims.iter_mut().zip(&other.dims) {
            dim.merge(other_dim);
        }
    }

    /// Mean of the per-coordinate standard deviations.
    pub fn deviation(&self) -> f64 {
        if self.dims.is_empty() {
            return f64::INFINITY;
        }
        let sum: f64 = self.dims.iter().map(|dim| dim.variance().sqrt()).sum();
        sum / self.dims.len() as f64
    }

    pub fn radius(&self, r_factor: f64) -> f64 {
        if self.weight() == 1.0 {
            0.0
        } else {
            self.deviation() * r_factor
        }
    }

    /// Relevance time. Clusters lighter than `2 · max_micro` report their mean timestamp.
    /// Heavier clusters add a normal quantile of the timestamp spread.
    pub fn relevance(&self, max_micro: f64) -> f64 {
        let mean = self.time.mean();
        if self.weight() < 2.0 * max_micro {
            return mean;
        }
        let sigma = self.time.variance().sqrt();
        let z = max_micro / (2.0 * self.weight());
        mean + sigma * std::f64::consts::SQRT_2 * inverse_erf(2.0 * z - 1.0)
    }
}

/// Taylor series of the inverse error function, enough terms for the relevance quantile.
fn inverse_erf(x: f64) -> f64 {
    let z = std::f64::consts::PI.sqrt() * x;
    let z2 = z * z;
    let mut power = z2 * z;
    let mut result = x / 2.0;
    result += power / 24.0;
    power *= z2;
    result += (7.0 / 960.0) * power;
    power *= z2;
    result += (127.0 * power) / 80_640.0;
    power *= z2;
    result += (4_369.0 * power) / 11_612_160.0;
    power *= z2;
    result += (34_807.0 * power) / 364_953_600.0;
    power *= z2;
    result += (20_036_983.0 * power) / 797_058_662_400.0;
    result
}
