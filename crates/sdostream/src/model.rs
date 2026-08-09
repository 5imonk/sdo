use std::collections::HashMap;
use std::sync::RwLock;

use rand_chacha::ChaCha8Rng;
use sdo::search::candidate_k_from;
use sdo::{DuplicateKey, ObserverHandle, ObserverIndex, SdoError, SdoModel};

use crate::config::SdoStreamConfig;
use crate::error::{Result, SdoStreamError};
use crate::observer::{batch_age, StreamMeta};
use crate::rank_cache::RankCache;

/// Dynamic streaming SDO model: [`SdoModel`] core plus fading and per-observer times.
pub struct SdoStreamModel {
    pub(crate) core: SdoModel,
    pub(crate) stream_meta: HashMap<ObserverIndex, StreamMeta>,
    pub(crate) fading: f64,
    rank_cache: RwLock<RankCache>,
}

impl SdoStreamModel {
    /// Empty model (no observers yet); hyperparameters from `config`.
    pub fn new(config: &SdoStreamConfig) -> Self {
        Self {
            core: SdoModel::new(&config.base),
            stream_meta: HashMap::new(),
            fading: config.fading(),
            rank_cache: RwLock::new(RankCache::new()),
        }
    }

    /// Build a full model with exactly `k` observers from `config.initial`.
    pub fn from_initial(config: &SdoStreamConfig, rng: &mut ChaCha8Rng) -> Result<Self> {
        config.validate()?;
        let spec = &config.initial;
        let k = config.k();
        let n_features = config.n_features();

        let mut model = Self::new(config);
        let points = spec.resolve_points(k, n_features, rng);
        let counts = spec.resolve_counts(k, rng);

        for (coords, count) in points.into_iter().zip(counts) {
            let handle = model
                .core
                .insert_observer(coords, count)
                .map_err(|DuplicateKey| SdoStreamError::Sdo(SdoError::DuplicateKey))?;
            model.stream_meta.insert(
                handle.observer_index,
                StreamMeta {
                    obs_at: spec.t0,
                    age: count,
                    age_at: spec.t0,
                },
            );
        }

        debug_assert_eq!(model.len(), k);
        model
            .rank_cache
            .write()
            .expect("rank cache lock")
            .seed_at(&model, spec.t0);
        Ok(model)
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

    pub fn has_observer(&self, obs: ObserverIndex) -> bool {
        self.core.entry_id(obs).is_some()
    }

    pub fn is_active(&self, obs: ObserverIndex) -> bool {
        self.core.is_active(obs)
    }

    pub fn active_epoch(&self) -> u64 {
        self.core.active_epoch()
    }

    pub fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        self.core.coords(obs)
    }

    pub fn set_count(&mut self, obs: ObserverIndex, count: f64) -> bool {
        self.core.set_count(obs, count)
    }

    /// Live observer indices (active and idle), unsorted.
    pub fn observer_indices(&self) -> Vec<ObserverIndex> {
        self.stream_meta.keys().copied().collect()
    }

    /// Currently SDO-active observer indices (requires a warm or uncached active cutoff).
    pub fn active_observer_indices(&self) -> Vec<ObserverIndex> {
        self.observer_indices()
            .into_iter()
            .filter(|&obs| self.is_active(obs))
            .collect()
    }

    pub fn maintain_active_tree(&self) -> bool {
        self.core.maintain_active_tree()
    }

    /// Warm the SDO active/idle cutoff cache (one sort). Call before parallel predict.
    /// Also syncs the active M-Tree via strategy when dirty / membership drifted.
    pub fn ensure_active_threshold(&mut self) {
        self.core.ensure_active_threshold();
    }

    pub fn knn(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        self.core.knn(point, k_neighbors)
    }

    pub fn knn_active(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        self.core.knn_active(point, k_neighbors)
    }

    /// All observer slots with stream metadata (active and idle).
    pub(crate) fn stream_observer_indices(&self) -> impl Iterator<Item = ObserverIndex> + '_ {
        self.stream_meta.keys().copied()
    }

    /// Cached sum of faded obs_count at `now`.
    pub fn observations_sum(&self, now: f64) -> f64 {
        self.rank_cache
            .write()
            .expect("rank cache lock")
            .observations_sum(self, now)
    }

    /// Worst observer for replacement at `now` (minimal `obs_count/age`).
    pub fn worst_index(&self, now: f64) -> Option<ObserverIndex> {
        self.rank_cache
            .write()
            .expect("rank cache lock")
            .worst_index(self, now)
    }

    /// All live observers sorted worst-first at `now` (for batch replace queue).
    pub fn observers_worst_first(&self, now: f64) -> Vec<ObserverIndex> {
        use crate::observer::observers_worst_first as sort_worst_first;

        sort_worst_first(
            &self.core,
            &self.stream_meta,
            self.fading,
            now,
            self.stream_observer_indices(),
        )
    }

    #[cfg(test)]
    pub(crate) fn worst_index_uncached(&self, now: f64) -> Option<ObserverIndex> {
        use crate::observer::observer_is_worse;

        let mut worst: Option<ObserverIndex> = None;
        for obs in self.stream_observer_indices() {
            worst = Some(match worst {
                None => obs,
                Some(w)
                    if observer_is_worse(
                        &self.core,
                        &self.stream_meta,
                        obs,
                        w,
                        self.fading,
                        now,
                    ) =>
                {
                    obs
                }
                Some(w) => w,
            });
        }
        worst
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
                obs_at: now,
                age: 1.0,
                age_at: now,
            },
        );
        self.rank_cache.write().expect("rank cache lock").on_insert(
            self,
            handle.observer_index,
            now,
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
        self.rank_cache
            .write()
            .expect("rank cache lock")
            .on_remove(worst);
        self.insert(coords, now)
    }

    /// Apply fit from repaired `nearest`; updates **obs_count** only (not `age`).
    pub fn update_observations(
        &mut self,
        nearest: &[(ObserverIndex, f64)],
        point: &[f64],
        now: f64,
    ) {
        let x = self.x();
        let need = if self.maintain_active_tree() {
            x
        } else {
            x.max(candidate_k_from(self.k(), self.n_active_observers(), x))
        };
        let fresh;
        let fit_neighbors = if nearest.len() < x {
            fresh = self.knn(point, need);
            fresh.as_slice()
        } else {
            nearest
        };
        let mut cache = self.rank_cache.write().expect("rank cache lock");
        for &(obs, _) in fit_neighbors.iter().take(x) {
            if !self.has_observer(obs) {
                continue;
            }
            let meta = self.stream_meta.get_mut(&obs).expect("stream meta");
            let mut count = self.core.count(obs).unwrap_or(0.0);
            count *= self.fading.powf(now - meta.obs_at);
            count += 1.0;
            self.core.set_count(obs, count);
            meta.obs_at = now;
        }
        for &(obs, _) in fit_neighbors.iter().take(x) {
            if !self.has_observer(obs) {
                continue;
            }
            cache.on_fit_observer(self, obs, now);
        }
    }

    /// Update **age** for every observer in `stream_meta` (active and idle) at batch end.
    pub fn update_age(&mut self, batch_times: &[f64]) {
        if batch_times.is_empty() {
            return;
        }
        let t_end = batch_times
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let contrib = batch_age(self.fading, batch_times, t_end);
        let f = self.fading;
        for meta in self.stream_meta.values_mut() {
            meta.age = f.powf(t_end - meta.age_at) * meta.age + contrib;
            meta.age_at = t_end;
        }
    }
}
