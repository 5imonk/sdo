use std::collections::BinaryHeap;
use std::cmp::Ordering;

use mtree::distance::{Distance, EuclideanDistance};
use mtree::Point;
use rand::Rng;
use rand_chacha::ChaCha8Rng;
use sdo::median_distances;

use crate::config::SdoStreamConfig;
use crate::observer::observer_is_worse;
use crate::store::ObserverStore;

/// Max-heap entry: largest distance at top; tie-break by larger index (dSalmon heap cmp).
#[derive(Clone, Copy)]
pub(crate) struct NearestEntry {
    pub(crate) distance: f64,
    pub(crate) index: usize,
}

impl Eq for NearestEntry {}

impl PartialEq for NearestEntry {
    fn eq(&self, other: &Self) -> bool {
        self.distance == other.distance && self.index == other.index
    }
}

impl Ord for NearestEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.distance
            .partial_cmp(&other.distance)
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.index.cmp(&other.index))
    }
}

impl PartialOrd for NearestEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn euclidean(a: &[f64], b: &[f64]) -> f64 {
    EuclideanDistance.distance(&Point(a.to_vec()), &Point(b.to_vec()))
}

pub(crate) fn push_nearest(heap: &mut BinaryHeap<NearestEntry>, distance: f64, index: usize, x: usize) {
    if heap.len() < x {
        heap.push(NearestEntry { distance, index });
        return;
    }
    if let Some(top) = heap.peek() {
        let replace = distance < top.distance
            || (distance == top.distance && index < top.index);
        if replace {
            heap.pop();
            heap.push(NearestEntry { distance, index });
        }
    }
}

/// Core SDOstream step (dSalmon `fitPredict_impl`). Returns `(score, sampled_observer)`.
pub fn fit_predict_impl(
    store: &mut ObserverStore,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_index: i64,
    last_added_index: i64,
    last_added_time: f64,
) -> (f64, bool) {
    let fading = config.fading();
    let x = config.x;
    let k = config.k;
    let active_fraction = config.active_fraction();
    let sampling_prefactor = config.sampling_prefactor();

    if store.is_empty() {
        let idx = store.alloc_index();
        store.insert_new(point.to_vec(), now, idx);
        return (0.0, true);
    }

    let sorted = store.indices_sorted(now);
    let n = sorted.len();
    let active_threshold = if n <= 1 {
        0
    } else {
        ((n - 1) as f64 * active_fraction) as usize
    };

    let mut nearest_heap: BinaryHeap<NearestEntry> = BinaryHeap::new();
    let mut observations_sum = 0.0;
    let mut worst_idx = sorted[0];
    let mut score = 0.0;

    for (i, &idx) in sorted.iter().enumerate() {
        let obs = store.get(idx).expect("sorted index exists");
        let distance = euclidean(point, &obs.coords);
        observations_sum += obs.observations * fading.powf(now - obs.time_touched);
        push_nearest(&mut nearest_heap, distance, idx, x);

        if i == active_threshold && !fit_only {
            let mut distances: Vec<f64> = nearest_heap.iter().map(|e| e.distance).collect();
            if !distances.is_empty() {
                score = median_distances(&mut distances);
            }
        }

        let worst_obs = store.get(worst_idx).expect("worst exists");
        let cur_obs = store.get(idx).expect("current exists");
        if observer_is_worse(cur_obs, worst_obs, fading, now) {
            worst_idx = idx;
        }
    }

    let nearest_pairs: Vec<(usize, f64)> = nearest_heap
        .into_iter()
        .map(|e| (e.index, e.distance))
        .collect();
    let observations_nearest_sum = store.update_nearest(&nearest_pairs, now);
    observations_sum += nearest_pairs.len() as f64;

    let u: f64 = rng.gen();
    let add_as_observer = (u * observations_sum * (last_index - last_added_index) as f64)
        < (sampling_prefactor * observations_nearest_sum * (now - last_added_time));

    let sampled = if add_as_observer {
        let new_index = store.alloc_index();
        if store.len() < k {
            store.insert_new(point.to_vec(), now, new_index);
        } else {
            store.replace_worst(worst_idx, point.to_vec(), now, new_index);
        }
        true
    } else {
        false
    };

    (score, sampled)
}
