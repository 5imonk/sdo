// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rand::Rng;
use rand_chacha::ChaCha8Rng;

use crate::error::{Result, SdoStreamError};

/// How the k initial observers are chosen at stream construction.
#[derive(Debug, Clone)]
pub struct InitialModelSpec {
    pub points: InitialPoints,
    pub t0: f64,
    pub counts: InitialCounts,
}

#[derive(Debug, Clone)]
pub enum InitialPoints {
    /// Uniform random coordinates in `[0, 1]^n_features`.
    RandomUnitSquare,
    /// Row-major `k × n_features` coordinates.
    Given(Vec<f64>),
}

#[derive(Debug, Clone)]
pub enum InitialCounts {
    /// Uniform random in `[0, 1)` per observer (via config seed).
    Random,
    /// One observation count per observer (length `k`).
    Given(Vec<f64>),
}

impl Default for InitialModelSpec {
    fn default() -> Self {
        Self {
            points: InitialPoints::RandomUnitSquare,
            t0: 0.0,
            counts: InitialCounts::Random,
        }
    }
}

impl InitialModelSpec {
    pub fn validate(&self, k: usize, n_features: usize) -> Result<()> {
        if !self.t0.is_finite() {
            return Err(SdoStreamError::InvalidInitialTime { t0: self.t0 });
        }
        if let InitialPoints::Given(ref data) = self.points {
            if data.len() != k * n_features {
                return Err(SdoStreamError::InitialPointsShape {
                    len: data.len(),
                    expected_rows: k,
                    n_features,
                });
            }
        }
        if let InitialCounts::Given(ref counts) = self.counts {
            if counts.len() != k {
                return Err(SdoStreamError::InitialCountsLength {
                    got: counts.len(),
                    expected: k,
                });
            }
            for (index, &count) in counts.iter().enumerate() {
                if !count.is_finite() || count < 0.0 {
                    return Err(SdoStreamError::InvalidInitialCount { index, count });
                }
            }
        }
        Ok(())
    }

    pub fn resolve_points(
        &self,
        k: usize,
        n_features: usize,
        rng: &mut ChaCha8Rng,
    ) -> Vec<Vec<f64>> {
        match &self.points {
            InitialPoints::RandomUnitSquare => (0..k)
                .map(|_| (0..n_features).map(|_| rng.gen::<f64>()).collect())
                .collect(),
            InitialPoints::Given(data) => (0..k)
                .map(|i| {
                    let start = i * n_features;
                    data[start..start + n_features].to_vec()
                })
                .collect(),
        }
    }

    pub fn resolve_counts(&self, k: usize, rng: &mut ChaCha8Rng) -> Vec<f64> {
        match &self.counts {
            InitialCounts::Random => (0..k).map(|_| rng.gen::<f64>()).collect(),
            InitialCounts::Given(counts) => counts.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    use crate::config::SdoStreamConfig;
    use crate::model::SdoStreamModel;

    #[test]
    fn given_points_and_counts() {
        let points: Vec<f64> = (0..5 * 2).map(|i| (i as f64) * 0.1).collect();
        let counts = vec![0.1, 0.2, 0.3, 0.4, 0.5];
        let spec = InitialModelSpec {
            points: InitialPoints::Given(points),
            t0: 5.0,
            counts: InitialCounts::Given(counts.clone()),
        };
        let mut rng = ChaCha8Rng::seed_from_u64(7);
        let config = SdoStreamConfig::new(5, 1, 0.0, 7, -1.0 / 0.99_f64.ln(), 2).with_initial(spec);
        let model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        assert_eq!(model.len(), 5);
        let mut got: Vec<f64> = model
            .core
            .iter_nodes()
            .map(|(obs, _)| model.core.count(obs).unwrap())
            .collect();
        got.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut expected = counts;
        expected.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(got, expected);
    }

    #[test]
    fn random_unit_square_in_bounds() {
        let mut rng = ChaCha8Rng::seed_from_u64(8);
        let config = SdoStreamConfig::new(10, 1, 0.0, 8, -1.0 / 0.99_f64.ln(), 4);
        let model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        for (obs, _) in model.core.iter_nodes() {
            for c in model.core.coords(obs).unwrap() {
                assert!((0.0..=1.0).contains(&c));
            }
        }
    }
}
