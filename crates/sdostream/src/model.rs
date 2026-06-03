use std::collections::HashMap;
use std::sync::RwLock;

use rand_chacha::ChaCha8Rng;
use sdo::{DuplicateKey, ObserverHandle, ObserverIndex, SdoError, SdoModel};

use crate::error::{Result, SdoStreamError};
use crate::init::InitialModelSpec;
use crate::observer::StreamMeta;
use crate::rank_cache::RankCache;

/// Dynamic streaming SDO model: [`SdoModel`] core plus fading and per-observer times.
pub struct SdoStreamModel {
    pub(crate) core: SdoModel,
    pub(crate) stream_meta: HashMap<ObserverIndex, StreamMeta>,
    pub(crate) fading: f64,
    rank_cache: RwLock<RankCache>,
}

impl SdoStreamModel {
    pub fn new_empty(k: usize, x: usize, rho: f64, n_features: usize, fading: f64) -> Self {
        Self {
            core: SdoModel::new_empty(k, x, rho, n_features),
            stream_meta: HashMap::new(),
            fading,
            rank_cache: RwLock::new(RankCache::new()),
        }
    }

    /// Build a full model with exactly `k` observers from `spec`.
    pub fn from_initial(
        k: usize,
        x: usize,
        rho: f64,
        n_features: usize,
        fading: f64,
        spec: &InitialModelSpec,
        rng: &mut ChaCha8Rng,
    ) -> Result<Self> {
        spec.validate(k, n_features)?;

        let mut model = Self::new_empty(k, x, rho, n_features, fading);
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
                    time_touched: spec.t0,
                    time_added: spec.t0,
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

    pub fn knn(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        self.core.knn(point, k_neighbors)
    }

    /// Full scan of faded observation counts at `now` (no cache).
    pub(crate) fn observations_sum_uncached(&self, now: f64) -> f64 {
        self.core
            .iter_active_nodes()
            .map(|(obs, _)| {
                let meta = self.stream_meta.get(&obs).expect("stream meta");
                let count = self.core.count(obs).unwrap_or(0.0);
                count * self.fading.powf(now - meta.time_touched)
            })
            .sum()
    }

    /// Cached sum of faded observation counts at `now`.
    pub fn observations_sum(&self, now: f64) -> f64 {
        self.rank_cache
            .write()
            .expect("rank cache lock")
            .observations_sum(self, now)
    }

    /// Worst observer for replacement at `now` (uses age-weighted comparison).
    pub fn worst_index(&self, now: f64) -> Option<ObserverIndex> {
        self.rank_cache
            .write()
            .expect("rank cache lock")
            .worst_index(self, now)
    }

    #[cfg(test)]
    pub(crate) fn worst_index_uncached(&self, now: f64) -> Option<ObserverIndex> {
        use crate::observer::observer_is_worse;

        let mut worst: Option<ObserverIndex> = None;
        for (obs, _) in self.core.iter_active_nodes() {
            worst = Some(match worst {
                None => obs,
                Some(w) if observer_is_worse(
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

    /// Hypothetical faded counts (fade+1) for sampling; does not mutate the model.
    pub fn preview_nearest_sum(&self, nearest: &[(ObserverIndex, f64)], now: f64) -> f64 {
        nearest
            .iter()
            .map(|&(obs, _)| {
                let meta = self.stream_meta.get(&obs).expect("stream meta");
                let count = self.core.count(obs).unwrap_or(0.0);
                let faded = count * self.fading.powf(now - meta.time_touched);
                faded + 1.0
            })
            .sum()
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
        self.rank_cache
            .write()
            .expect("rank cache lock")
            .on_insert(self, handle.observer_index, now);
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

    /// Apply phase-3 fit from stored kNN; skips observers removed in phase 2.
    pub fn apply_fit_nearest(&mut self, nearest: &[(ObserverIndex, f64)], now: f64) {
        let mut cache = self.rank_cache.write().expect("rank cache lock");
        for &(obs, _) in nearest {
            if !self.has_observer(obs) {
                continue;
            }
            let meta = self.stream_meta.get_mut(&obs).expect("stream meta");
            let mut count = self.core.count(obs).unwrap_or(0.0);
            count *= self.fading.powf(now - meta.time_touched);
            count += 1.0;
            self.core.set_count(obs, count);
            meta.time_touched = now;
            cache.on_fit_observer(self, obs, now);
        }
    }
}
