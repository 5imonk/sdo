use std::collections::BinaryHeap;

use mtree::distance::{Distance, EuclideanDistance};
use mtree::Point;
use sdo::{median_distances, SdoModel};

use crate::config::SdoStreamConfig;
use crate::search::{push_nearest, NearestEntry};

/// Score one point at `now` without updating the model (dSalmon streaming score).
pub fn score_at_time(model: &SdoModel, config: &SdoStreamConfig, point: &[f64], now: f64) -> f64 {
    if model.is_empty() {
        return 0.0;
    }

    let x = config.x;
    let active_fraction = config.active_fraction();
    let sorted = model.indices_sorted_faded(now);
    let n = sorted.len();
    let active_threshold = if n <= 1 {
        0
    } else {
        ((n - 1) as f64 * active_fraction) as usize
    };

    let mut heap: BinaryHeap<NearestEntry> = BinaryHeap::new();
    for (i, &idx) in sorted.iter().enumerate() {
        let obs = model.get(idx).expect("idx");
        let d = EuclideanDistance.distance(&Point(point.to_vec()), &Point(obs.coords.clone()));
        push_nearest(&mut heap, d, idx, x);
        if i == active_threshold {
            let mut distances: Vec<f64> = heap.iter().map(|e| e.distance).collect();
            return if distances.is_empty() {
                0.0
            } else {
                median_distances(&mut distances)
            };
        }
    }
    0.0
}
