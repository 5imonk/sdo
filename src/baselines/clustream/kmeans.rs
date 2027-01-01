// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use crate::baselines::distance::euclidean;

/// Incremental k-means. Each accepted point mixes into the nearest center with weight `halflife`:
/// `c ← (1 - halflife) c + halflife x`.
/// The other centers stay put. The initial centers are standard normal draws from the same
/// generator the reference oracle uses for a given seed, so a refit is deterministic.
pub struct KMeans {
    n_clusters: usize,
    halflife: f64,
    mu: f64,
    sigma: f64,
    rng: PyRandom,
    centers: Vec<Vec<f64>>,
    ready: bool,
}

impl KMeans {
    pub fn new(n_clusters: usize, halflife: f64, mu: f64, sigma: f64, seed: u64) -> Self {
        Self {
            n_clusters,
            halflife,
            mu,
            sigma,
            rng: PyRandom::seed(seed),
            centers: Vec::new(),
            ready: false,
        }
    }

    pub fn learn_one(&mut self, x: &[f64]) {
        if !self.ready {
            self.centers = (0..self.n_clusters)
                .map(|_| {
                    (0..x.len())
                        .map(|_| self.rng.gauss(self.mu, self.sigma))
                        .collect()
                })
                .collect();
            self.ready = true;
        }
        let best = nearest(&self.centers, x);
        let step = self.halflife;
        for (coord, &value) in self.centers[best].iter_mut().zip(x) {
            *coord = (1.0 - step) * *coord + step * value;
        }
    }

    pub fn predict_one(&self, x: &[f64]) -> i64 {
        if !self.ready {
            return 0;
        }
        nearest(&self.centers, x) as i64
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn centers(&self) -> &[Vec<f64>] {
        &self.centers
    }
}

fn nearest(centers: &[Vec<f64>], x: &[f64]) -> usize {
    let mut best = 0usize;
    let mut best_distance = f64::INFINITY;
    for (idx, center) in centers.iter().enumerate() {
        let distance = euclidean(center, x);
        if distance < best_distance {
            best_distance = distance;
            best = idx;
        }
    }
    best
}

/// CPython `random.Random`: MT19937 seeded like `Random(seed)`, and Box-Muller `gauss`.
struct PyRandom {
    mt: [u32; 624],
    idx: usize,
    spare: Option<f64>,
}

impl PyRandom {
    fn seed(seed: u64) -> Self {
        let key = if seed == 0 {
            vec![0u32]
        } else {
            let mut n = seed;
            let mut key = Vec::new();
            while n > 0 {
                key.push((n & 0xffff_ffff) as u32);
                n >>= 32;
            }
            key
        };
        Self {
            mt: init_by_array(&key),
            idx: 624,
            spare: None,
        }
    }

    fn random(&mut self) -> f64 {
        let a = (self.next_u32() >> 5) as f64;
        let b = (self.next_u32() >> 6) as f64;
        (a * 67_108_864.0 + b) * (1.0 / 9_007_199_254_740_992.0)
    }

    fn gauss(&mut self, mu: f64, sigma: f64) -> f64 {
        if let Some(z) = self.spare.take() {
            return mu + z * sigma;
        }
        let u1 = self.random();
        let u2 = self.random();
        let angle = u1 * std::f64::consts::TAU;
        let magnitude = (-2.0 * (1.0 - u2).ln()).sqrt();
        self.spare = Some(angle.sin() * magnitude);
        mu + angle.cos() * magnitude * sigma
    }

    fn next_u32(&mut self) -> u32 {
        if self.idx >= 624 {
            twist(&mut self.mt);
            self.idx = 0;
        }
        let mut y = self.mt[self.idx];
        self.idx += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
}

fn init_by_array(key: &[u32]) -> [u32; 624] {
    const N: usize = 624;
    let mut mt = [0u32; N];
    mt[0] = 19_650_218;
    for i in 1..N {
        let prev = mt[i - 1];
        mt[i] = 1_812_433_253u32
            .wrapping_mul(prev ^ (prev >> 30))
            .wrapping_add(i as u32);
    }
    let mut i = 1usize;
    let mut j = 0usize;
    for _ in 0..N.max(key.len()) {
        let prev = mt[i - 1];
        mt[i] = (mt[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_664_525))
            .wrapping_add(key[j])
            .wrapping_add(j as u32);
        i += 1;
        j += 1;
        if i >= N {
            mt[0] = mt[N - 1];
            i = 1;
        }
        if j >= key.len() {
            j = 0;
        }
    }
    for _ in 0..(N - 1) {
        let prev = mt[i - 1];
        mt[i] = (mt[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
        i += 1;
        if i >= N {
            mt[0] = mt[N - 1];
            i = 1;
        }
    }
    mt[0] = 0x8000_0000;
    mt
}

fn twist(mt: &mut [u32; 624]) {
    const N: usize = 624;
    const M: usize = 397;
    const MATRIX_A: u32 = 0x9908_b0df;
    const UPPER: u32 = 0x8000_0000;
    const LOWER: u32 = 0x7fff_ffff;
    for kk in 0..N {
        let y = (mt[kk] & UPPER) | (mt[(kk + 1) % N] & LOWER);
        let mag = if y & 1 == 1 { MATRIX_A } else { 0 };
        mt[kk] = mt[(kk + M) % N] ^ (y >> 1) ^ mag;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_seed_zero_matches_the_first_draw() {
        let mut rng = PyRandom::seed(0);
        let first = rng.random();
        assert!((first - 0.844_421_851_525_048_1).abs() < 1e-15);
    }

    #[test]
    fn first_centers_match_the_reference_seed() {
        let mut km = KMeans::new(2, 0.5, 0.0, 1.0, 0);
        km.learn_one(&[0.0, 0.0]);
        let centers = km.centers();
        assert!((centers[0][0] - 0.941_715_404_680_664_4).abs() < 1e-12);
        assert!((centers[0][1] - -1.396_578_104_701_149_8).abs() < 1e-12);
        assert!((centers[1][0] - -0.339_857_224_039_210_54).abs() < 1e-12);
        assert!((centers[1][1] - 0.185_251_783_730_329_9).abs() < 1e-12);
    }
}
