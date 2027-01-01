// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use crate::baselines::distance::euclidean;

use super::micro::MicroCluster;

struct Buffered {
    x: Vec<f64>,
    covered: bool,
}

pub fn initial_clusters(
    points: &[Vec<f64>],
    epsilon: f64,
    mu: f64,
    timestamp: i64,
    decaying: f64,
) -> Vec<MicroCluster> {
    let mut buffer: Vec<Buffered> = points
        .iter()
        .map(|x| Buffered {
            x: x.clone(),
            covered: false,
        })
        .collect();
    let mut clusters = Vec::new();
    for i in 0..buffer.len() {
        if buffer[i].covered {
            continue;
        }
        buffer[i].covered = true;
        // The seed is already marked, so the neighborhood does not contain it.
        // The seed itself is the first point of the new leader.
        let mut neighborhood = Vec::new();
        for j in 0..buffer.len() {
            if buffer[j].covered {
                continue;
            }
            if euclidean(&buffer[i].x, &buffer[j].x) < epsilon {
                neighborhood.push(j);
            }
        }
        if neighborhood.len() as f64 > mu {
            let mut cluster = MicroCluster::new(&buffer[i].x, timestamp, decaying);
            for j in neighborhood {
                if !buffer[j].covered {
                    buffer[j].covered = true;
                    cluster.insert(&buffer[j].x, timestamp);
                }
            }
            clusters.push(cluster);
        } else {
            buffer[i].covered = false;
        }
    }
    clusters
}

/// Offline labels on the potential leaders.
/// Two leaders are directly density-reachable when both weights exceed `mu`,
/// their centers are closer than `2ε`, and not farther apart than the sum of their radii.
/// The walk does not require a core-point recursion beyond that neighbor test.
/// Returns `-1` when there is no potential leader.
pub fn offline_label(
    leaders: &[MicroCluster],
    epsilon: f64,
    mu: f64,
    timestamp: i64,
    x: &[f64],
) -> i64 {
    if leaders.is_empty() {
        return -1;
    }
    let mut labels = vec![None; leaders.len()];
    let mut count = -1i64;
    for index in 0..leaders.len() {
        if labels[index].is_some() {
            continue;
        }
        count += 1;
        labels[index] = Some(count);
        let mut seed: Vec<usize> = neighbors(leaders, index, epsilon, mu, timestamp);
        while let Some(&front) = seed.first() {
            if labels[front].is_some() {
                seed.remove(0);
                continue;
            }
            labels[front] = Some(count);
            for next in neighbors(leaders, front, epsilon, mu, timestamp) {
                if labels[next].is_none() {
                    seed.push(next);
                }
            }
        }
    }
    let mut merged: Vec<(i64, Vec<f64>)> = Vec::new();
    for label in 0..=count {
        let mut linear = vec![0.0; x.len()];
        let mut mass = 0.0;
        for (idx, leader) in leaders.iter().enumerate() {
            if labels[idx] != Some(label) {
                continue;
            }
            let center = leader.center();
            let n = leader.n();
            mass += n;
            for (slot, coord) in linear.iter_mut().enumerate() {
                *coord += center[slot] * n;
            }
        }
        if mass > 0.0 {
            for coord in &mut linear {
                *coord /= mass;
            }
        }
        merged.push((label, linear));
    }
    let mut best = -1i64;
    let mut best_distance = f64::INFINITY;
    for (label, center) in &merged {
        let distance = euclidean(center, x);
        if distance < best_distance {
            best_distance = distance;
            best = *label;
        }
    }
    best
}

fn neighbors(
    leaders: &[MicroCluster],
    index: usize,
    epsilon: f64,
    mu: f64,
    timestamp: i64,
) -> Vec<usize> {
    let mut found = Vec::new();
    for (other, leader) in leaders.iter().enumerate() {
        if other != index && reachable(&leaders[index], leader, epsilon, mu, timestamp) {
            found.push(other);
        }
    }
    found
}

fn reachable(
    left: &MicroCluster,
    right: &MicroCluster,
    epsilon: f64,
    mu: f64,
    timestamp: i64,
) -> bool {
    if left.weight(timestamp) <= mu || right.weight(timestamp) <= mu {
        return false;
    }
    let distance = euclidean(&left.center(), &right.center());
    distance < 2.0 * epsilon && distance <= left.radius() + right.radius()
}
