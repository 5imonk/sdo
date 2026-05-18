use std::collections::HashMap;

use sdo::{DuplicateKey, ObserverHandle, ObserverIndex, SdoModel};

use crate::observer::{faded_observations, observer_is_worse, FadedSortKey, StreamMeta};

/// Dynamic streaming SDO model: [`SdoModel`] core plus fading and per-observer times.
pub struct SdoStreamModel {
    pub(crate) core: SdoModel,
    pub(crate) stream_meta: HashMap<ObserverIndex, StreamMeta>,
    pub(crate) fading: f64,
}

impl SdoStreamModel {
    pub fn new_empty(k: usize, x: usize, rho: f64, n_features: usize, fading: f64) -> Self {
        Self {
            core: SdoModel::new_empty(k, x, rho, n_features),
            stream_meta: HashMap::new(),
            fading,
        }
    }

    pub fn len(&self) -> usize {
        self.core.n_observers()
    }

    pub fn is_empty(&self) -> bool {
        self.core.is_empty_observers()
    }

    pub fn fading(&self) -> f64 {
        self.fading
    }

    pub fn k(&self) -> usize {
        self.core.k
    }

    pub fn x(&self) -> usize {
        self.core.x
    }

    pub fn rho(&self) -> f64 {
        self.core.rho
    }

    pub fn n_features(&self) -> usize {
        self.core.n_features
    }

    pub fn k_idle(&self) -> usize {
        self.core.k_idle()
    }

    pub fn n_active_observers(&self) -> usize {
        self.core.n_active_observers()
    }

    pub fn is_active(&self, obs: ObserverIndex) -> bool {
        self.core.is_active(obs)
    }

    pub fn knn(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        self.core.knn(point, k_neighbors)
    }

    fn max_time_touched(&self, now: f64) -> f64 {
        self.stream_meta
            .values()
            .map(|m| m.time_touched)
            .fold(now, f64::max)
    }

    pub fn indices_sorted_faded(&self, now: f64) -> Vec<ObserverIndex> {
        let common = self.max_time_touched(now);
        let mut keys: Vec<FadedSortKey> = self
            .core
            .iter_active_nodes()
            .map(|(obs, _)| {
                let meta = self.stream_meta.get(&obs).expect("stream meta");
                FadedSortKey {
                    faded_p: faded_observations(&self.core, meta, obs, self.fading, now, common),
                    observer_index: obs,
                }
            })
            .collect();
        keys.sort();
        keys.into_iter().map(|k| k.observer_index).collect()
    }

    pub fn observations_sum(&self, now: f64) -> f64 {
        self.core
            .iter_active_nodes()
            .map(|(obs, _)| {
                let meta = self.stream_meta.get(&obs).expect("stream meta");
                let count = self.core.count(obs).unwrap_or(0.0);
                count * self.fading.powf(now - meta.time_touched)
            })
            .sum()
    }

    pub fn worst_index(&self, now: f64) -> Option<ObserverIndex> {
        let sorted = self.indices_sorted_faded(now);
        let first = *sorted.first()?;
        let mut worst = first;
        for &obs in sorted.iter().skip(1) {
            if observer_is_worse(&self.core, &self.stream_meta, obs, worst, self.fading, now) {
                worst = obs;
            }
        }
        Some(worst)
    }

    pub fn insert(
        &mut self,
        coords: Vec<f64>,
        now: f64,
    ) -> std::result::Result<ObserverHandle, DuplicateKey> {
        let handle = self.core.insert_observer(coords, 1.0)?;
        self.stream_meta.insert(
            handle.observer_index,
            StreamMeta {
                time_touched: now,
                time_added: now,
            },
        );
        Ok(handle)
    }

    pub fn replace(
        &mut self,
        worst: ObserverIndex,
        coords: Vec<f64>,
        now: f64,
    ) -> std::result::Result<ObserverHandle, DuplicateKey> {
        self.core.remove_observer(worst);
        self.stream_meta.remove(&worst);
        self.insert(coords, now)
    }

    pub fn update_nearest(&mut self, nearest: &[(ObserverIndex, f64)], now: f64) -> f64 {
        let mut nearest_sum = 0.0;
        for &(obs, _) in nearest {
            let meta = self.stream_meta.get_mut(&obs).expect("stream meta");
            let mut count = self.core.count(obs).unwrap_or(0.0);
            count *= self.fading.powf(now - meta.time_touched);
            count += 1.0;
            self.core.set_count(obs, count);
            meta.time_touched = now;
            nearest_sum += count;
        }
        nearest_sum
    }
}
