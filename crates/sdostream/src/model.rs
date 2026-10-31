use std::collections::HashMap;
use std::sync::RwLock;

use rand_chacha::ChaCha8Rng;
use sdo::{
    observer_gt, ActiveCutoff, DuplicateKey, ObserverHandle, ObserverIndex, SdoError, SdoModel,
};

use crate::config::SdoStreamConfig;
use crate::cutoff::CutoffCache;
use crate::error::{Result, SdoStreamError};
use crate::observer::{batch_age, faded_age, faded_obs_count, StreamMeta};
use crate::rank_cache::RankCache;

/// Dynamic streaming SDO model: [`SdoModel`] core plus fading and per-observer times.
pub struct SdoStreamModel {
    pub(crate) core: SdoModel,
    pub(crate) stream_meta: HashMap<ObserverIndex, StreamMeta>,
    pub(crate) fading: f64,
    rank_cache: RwLock<RankCache>,
    /// Shared nearest-list cache (density and optional graph cutoffs).
    ///
    /// Allocated when complementarity IPW is enabled, and/or when clustering enables graph
    /// ranks via [`Self::enable_cutoff_cache`] / [`Self::set_cutoff_config`].
    cutoff: Option<CutoffCache>,
}

impl SdoStreamModel {
    /// Empty model (no observers yet); hyperparameters from `config`.
    pub fn new(config: &SdoStreamConfig) -> Self {
        let cutoff = config
            .uses_complementarity()
            .then(|| CutoffCache::new(config.density_cutoff_config()));
        Self {
            core: SdoModel::new(&config.base),
            stream_meta: HashMap::new(),
            fading: config.fading(),
            rank_cache: RwLock::new(RankCache::new()),
            cutoff,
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

        for (i, (coords, count)) in points.into_iter().zip(counts).enumerate() {
            let handle = model
                .core
                .insert_observer(coords, count, &i)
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

    fn faded_count_at(&self, obs: ObserverIndex, now: f64) -> f64 {
        let meta = self.stream_meta.get(&obs).expect("stream meta");
        faded_obs_count(&self.core, meta, obs, self.fading, now)
    }

    fn compute_active_cutoff_at(&self, now: f64) -> ActiveCutoff {
        if self.k_idle() == 0 {
            return ActiveCutoff::AllActive;
        }
        let mut indices: Vec<ObserverIndex> = self.stream_observer_indices().collect();
        indices.sort_by(|&a, &b| {
            let ca = self.faded_count_at(a, now);
            let cb = self.faded_count_at(b, now);
            cb.partial_cmp(&ca)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(&b))
        });
        let pos = self.n_active_observers();
        match indices.get(pos).copied() {
            Some(obs) => ActiveCutoff::FirstIdle {
                obs,
                count: self.faded_count_at(obs, now),
                ref_time: Some(now),
            },
            None => ActiveCutoff::AllActive,
        }
    }

    /// Like [`Self::is_active`], but returns `false` when the active cutoff is cold
    /// (e.g. mid-sampling after insert/replace invalidated the cache).
    ///
    /// Prefer this inside nearest-list maintenance so density-only paths never panic;
    /// graph ranks are refreshed properly after the next [`Self::fit`].
    pub fn is_active_or_false(&self, obs: ObserverIndex) -> bool {
        if self.core.active_cutoff_cached().is_none() {
            return false;
        }
        self.is_active(obs)
    }

    /// Whether `obs` is SDO-active under the faded count cutoff stored on [`Self::core`].
    ///
    /// Requires a prior [`Self::fit`] after the last cutoff-invalidating core mutation.
    pub fn is_active(&self, obs: ObserverIndex) -> bool {
        if !self.has_observer(obs) {
            return false;
        }
        match self
            .core
            .active_cutoff_cached()
            .expect("call SdoStreamModel::fit(now) before is_active")
        {
            ActiveCutoff::AllActive => true,
            ActiveCutoff::FirstIdle {
                obs: threshold,
                count: count_at_ref,
                ref_time,
            } => {
                let t = ref_time.expect("stream FirstIdle cutoff must set ref_time");
                let count = self.faded_count_at(obs, t);
                observer_gt(count, obs, count_at_ref, threshold)
            }
        }
    }

    pub fn active_epoch(&self) -> u64 {
        self.core.active_epoch()
    }

    pub fn coords(&self, obs: ObserverIndex) -> Option<Vec<f64>> {
        self.core.coords(obs)
    }

    /// M-Tree metric between two observers (`d + |ε_a − ε_b|`).
    pub fn distance_between(&self, a: ObserverIndex, b: ObserverIndex) -> Option<f64> {
        self.core.distance_between(a, b)
    }

    /// Raw fit observation count stored in the tree (unfaded).
    pub fn count(&self, obs: ObserverIndex) -> Option<f64> {
        self.core.count(obs)
    }

    /// Faded fit observation count at `now`: `count · f^(now − obs_at)`.
    pub fn faded_obs_count(&self, obs: ObserverIndex, now: f64) -> Option<f64> {
        let meta = self.stream_meta.get(&obs)?;
        Some(faded_obs_count(&self.core, meta, obs, self.fading, now))
    }

    /// Faded theoretical age at `now`: `age · f^(now − age_at)`.
    pub fn faded_age(&self, obs: ObserverIndex, now: f64) -> Option<f64> {
        let meta = self.stream_meta.get(&obs)?;
        Some(faded_age(meta, self.fading, now))
    }

    pub fn set_count(&mut self, obs: ObserverIndex, count: f64) -> bool {
        self.core.set_count(obs, count)
    }

    /// Live observer indices (active and idle), unsorted.
    pub fn observer_indices(&self) -> Vec<ObserverIndex> {
        self.stream_meta.keys().copied().collect()
    }

    /// Currently SDO-active observer indices (requires a warm cutoff via [`Self::fit`]).
    pub fn active_observer_indices(&self) -> Vec<ObserverIndex> {
        self.observer_indices()
            .into_iter()
            .filter(|&obs| self.is_active(obs))
            .collect()
    }

    /// Warm the faded active/idle cutoff into the core cache (one sort at `now`).
    ///
    /// Recomputes only when dirty; a warm cache is left unchanged (faded ranking is time-invariant
    /// under pure fading). Call before parallel predict/query.
    pub fn fit(&mut self, now: f64) {
        if self.core.active_cutoff_cached().is_none() {
            let cutoff = self.compute_active_cutoff_at(now);
            self.core.set_active_cutoff(Some(cutoff));
        }
    }

    pub fn knn(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        self.core.knn(point, k_neighbors)
    }

    pub fn knn_active(&self, point: &[f64], k_neighbors: usize) -> Vec<(ObserverIndex, f64)> {
        self.core
            .knn_filtered(point, k_neighbors, |obs| self.is_active(obs))
    }

    /// k-nearest other live observers from a stored observer.
    pub fn knn_from_observer(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.core.knn_from_observer(obs, k_neighbors, include_self)
    }

    /// Live k-NN from an observer with optional distance bounds (`min < dist ≤ max`).
    pub fn knn_live_from_observer_min(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
        min_radius: Option<f64>,
        max_radius: Option<f64>,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.core.knn_filtered_from_observer_min(
            obs,
            k_neighbors,
            include_self,
            true,
            min_radius,
            max_radius,
            |_| true,
        )
    }

    /// Whether a [`CutoffCache`] is allocated.
    pub fn has_density_cache(&self) -> bool {
        self.cutoff.is_some()
    }

    /// Allocate or replace the cutoff cache (used by clustering to enable `chi`).
    pub fn enable_cutoff_cache(&mut self, config: crate::cutoff::CutoffConfig) {
        self.cutoff = Some(CutoffCache::new(config));
    }

    /// Update cutoff config in place (e.g. set `chi` from clust).
    pub fn set_cutoff_config(&mut self, config: crate::cutoff::CutoffConfig) {
        match self.cutoff.as_mut() {
            Some(cache) => cache.set_config(config),
            None => self.cutoff = Some(CutoffCache::new(config)),
        }
    }

    /// Ensure nearest lists exist and are hard-valid (lazy). No-op without a cache.
    pub fn refresh_density(&mut self) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        cache.ensure_ready(self);
        self.cutoff = Some(cache);
    }

    /// End of a sampling replace batch: purge `for_removal`, repair hard violations.
    pub fn end_cutoff_sampling_batch(&mut self) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        cache.end_sampling_batch(self);
        cache.recompute_global(self);
        self.cutoff = Some(cache);
    }

    /// After fit / active flips: validate + repair against the **current** lagged global,
    /// then refresh the median. Prefer [`Self::ensure_cutoffs_after_fit`] when the caller
    /// wants to choose DFS global before committing a new median (clust).
    pub fn refresh_cutoffs_after_fit(&mut self) {
        self.ensure_cutoffs_after_fit();
        self.recompute_cutoff_global();
    }

    /// Drop dead observers, recompute density/graph cutoffs after active flips, repair
    /// Hard 1–3 against the **lagged** global. Does **not** update `global`.
    pub fn ensure_cutoffs_after_fit(&mut self) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        cache.ensure_valid_after_fit(self);
        self.cutoff = Some(cache);
    }

    /// Repair nearest lists so Hard 3 holds for `global` (stricter ball when global grows).
    pub fn ensure_cutoffs_for_global(&mut self, global: f64) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        cache.ensure_valid_for_global(self, global);
        self.cutoff = Some(cache);
    }

    /// Median of graph (or density) cutoffs without writing lagged `global`.
    pub fn median_cutoff_value(&self) -> f64 {
        self.cutoff
            .as_ref()
            .map(|c| c.median_cutoff(self))
            .unwrap_or(0.0)
    }

    /// Model-density cutoff (x-th other live observer) from the shared nearest list.
    pub fn model_density(&self, obs: ObserverIndex) -> Option<f64> {
        self.cutoff.as_ref()?.density_cutoff(obs)
    }

    /// Graph cutoff (χ-th active neighbor); `None` if graph ranks are disabled / missing.
    pub fn model_graph_cutoff(&self, obs: ObserverIndex) -> Option<f64> {
        self.cutoff.as_ref()?.graph_cutoff(obs)
    }

    /// Up to `n` live nearest neighbors from the cutoff cache.
    pub fn density_nearest(&self, obs: ObserverIndex, n: usize) -> Option<Vec<(ObserverIndex, f64)>> {
        self.cutoff.as_ref()?.live_nearest_prefix(obs, n)
    }

    pub fn density_cache(&self) -> Option<&CutoffCache> {
        self.cutoff.as_ref()
    }

    pub fn cutoff_cache_mut(&mut self) -> Option<&mut CutoffCache> {
        self.cutoff.as_mut()
    }

    /// Lagged global from the cutoff cache (`0` if absent / not ready).
    pub fn cutoff_global(&self) -> f64 {
        self.cutoff
            .as_ref()
            .map(|c| c.global())
            .unwrap_or(0.0)
    }

    pub fn cutoff_global_ready(&self) -> bool {
        self.cutoff
            .as_ref()
            .map(|c| c.global_ready())
            .unwrap_or(false)
    }

    pub fn commit_cutoff_global(&mut self, global: f64) {
        if let Some(c) = self.cutoff.as_mut() {
            c.commit_global(global);
        }
    }

    pub fn recompute_cutoff_global(&mut self) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        cache.recompute_global(self);
        self.cutoff = Some(cache);
    }

    /// Truncate a nearest list (tests / repair experiments).
    pub fn shrink_cutoff_nearest(&mut self, obs: ObserverIndex, keep: usize) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        cache.shrink_nearest(self, obs, keep);
        self.cutoff = Some(cache);
    }

    fn with_cutoff_mut(&mut self, f: impl FnOnce(&mut CutoffCache, &SdoStreamModel)) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        f(&mut cache, self);
        self.cutoff = Some(cache);
    }

    /// k-nearest **active** observers from a stored observer (after [`Self::fit`]).
    pub fn knn_active_from_observer(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.knn_until_active_from_observer(obs, k_neighbors, include_self, false)
    }

    /// k-NN until `k_neighbors` actives; optionally include idle inside that radius.
    pub fn knn_until_active_from_observer(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
        include_inactive: bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.knn_until_active_from_observer_min(
            obs,
            k_neighbors,
            include_self,
            include_inactive,
            None,
            None,
        )
    }

    /// Like [`Self::knn_until_active_from_observer`], restricted to `min < dist ≤ max`.
    pub fn knn_until_active_from_observer_min(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
        include_inactive: bool,
        min_radius: Option<f64>,
        max_radius: Option<f64>,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.core.knn_filtered_from_observer_min(
            obs,
            k_neighbors,
            include_self,
            include_inactive,
            min_radius,
            max_radius,
            |idx| self.is_active(idx),
        )
    }

    /// Other live observers in `min < dist ≤ max` (`min = None` → `dist ≤ max`).
    pub fn neighbors_annulus_from_observer(
        &self,
        obs: ObserverIndex,
        min_radius: Option<f64>,
        max_radius: f64,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.core
            .neighbors_annulus_from_observer(obs, min_radius, max_radius)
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

    /// Up to `limit` live observers, worst-first at `now` (batch replace queue).
    pub fn observers_worst_first(&self, now: f64, limit: usize) -> Vec<ObserverIndex> {
        use crate::observer::observers_worst_first as sort_worst_first;

        sort_worst_first(
            &self.core,
            &self.stream_meta,
            self.fading,
            now,
            self.stream_observer_indices(),
            limit,
        )
    }

    pub fn insert(
        &mut self,
        coords: Vec<f64>,
        now: f64,
    ) -> std::result::Result<ObserverHandle, DuplicateKey> {
        let handle = self.core.insert_observer(coords, 1.0, &now.to_bits())?;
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
        // Incremental nearest update (no replaced observer).
        self.with_cutoff_mut(|cache, model| {
            cache.on_insert(model, handle.observer_index, None);
        });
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
        let handle = self.core.insert_observer(coords, 1.0, &now.to_bits())?;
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
        // New observer's list + propagate; `worst` stays as for_removal until batch end.
        self.with_cutoff_mut(|cache, model| {
            cache.on_insert(model, handle.observer_index, Some(worst));
        });
        Ok(handle)
    }

    /// Apply fit from repaired `nearest`; updates **obs_count** only (not `age`).
    ///
    /// `weight` is added to each of up to `x` neighbors (plain SDO uses `1.0`). Age remains
    /// unweighted via [`Self::age`].
    pub fn observe(
        &mut self,
        nearest: &[(ObserverIndex, f64)],
        point: &[f64],
        now: f64,
        fit_only: bool,
        weight: f64,
    ) {
        self.observe_with(nearest, point, now, fit_only, |_| weight);
    }

    /// Like [`Self::observe`], but each hit observer gets its own weight from `weight_of`.
    pub fn observe_with(
        &mut self,
        nearest: &[(ObserverIndex, f64)],
        point: &[f64],
        now: f64,
        fit_only: bool,
        mut weight_of: impl FnMut(ObserverIndex) -> f64,
    ) {
        let x = self.x();
        let fresh;
        let to_observe = if nearest.len() < x {
            // TODO: Ranged knn possible as well to calculate only farther neighbors than whats known from nearest
            fresh = if fit_only {
                self.knn(point, x)
            } else {
                // Replace/prior rows may have dirty'd the cutoff; knn_active needs fit first.
                self.fit(now);
                self.knn_active(point, x)
            };
            fresh.as_slice()
        } else {
            nearest
        };
        let mut observed = Vec::new();
        for &(obs, _) in to_observe.iter().take(x) {
            if !self.has_observer(obs) {
                continue;
            }
            let raw = weight_of(obs);
            let hit = if raw.is_finite() && raw > 0.0 {
                raw
            } else {
                0.0
            };
            let meta = self.stream_meta.get_mut(&obs).expect("stream meta");
            let mut count = self.core.count(obs).unwrap_or(0.0);
            count *= self.fading.powf(now - meta.obs_at);
            count += hit;
            self.core.set_count(obs, count);
            meta.obs_at = now;
            observed.push(obs);
        }
        if !observed.is_empty() {
            self.core.invalidate_threshold_cache();
        }
        let mut cache = self.rank_cache.write().expect("rank cache lock");
        for obs in observed {
            cache.on_fit_observer(self, obs, now);
        }
    }

    /// Update **age** for every observer in `stream_meta` (active and idle) at batch end.
    pub fn age(&mut self, timestamps: &[f64]) {
        if timestamps.is_empty() {
            return;
        }
        let t_end = timestamps.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let contrib = batch_age(self.fading, timestamps, t_end);
        let f = self.fading;
        for meta in self.stream_meta.values_mut() {
            meta.age = f.powf(t_end - meta.age_at) * meta.age + contrib;
            meta.age_at = t_end;
        }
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn density_cache_only_when_complementarity_enabled() {
        let with_ipw = SdoStreamConfig::new(4, 2, 0.5, 0, 100.0, 2);
        assert!(with_ipw.uses_complementarity());
        assert!(SdoStreamModel::new(&with_ipw).has_density_cache());

        let plain = SdoStreamConfig::new(4, 2, 0.5, 0, 100.0, 2)
            .with_importance_weighted_sampling(false)
            .with_importance_weighted_observe(false);
        assert!(!plain.uses_complementarity());
        let mut model = SdoStreamModel::new(&plain);
        assert!(!model.has_density_cache());
        model.refresh_density(); // no-op
        assert!(model.model_density(0).is_none());
    }

    #[test]
    fn active_cutoff_uses_faded_counts_not_raw() {
        // k=2, ρ=0.5 → exactly one active. Raw order A>B, faded-at-10 order B>A.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![10.0, 8.0]),
        };
        // T such that f = exp(-1/T) = 0.5 → T = 1/ln(2)
        let t = 1.0 / std::f64::consts::LN_2;
        let config = SdoStreamConfig::new(2, 1, 0.5, 0, t, 1).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();

        let mut obs: Vec<_> = model.stream_observer_indices().collect();
        obs.sort();
        let (a, b) = (obs[0], obs[1]);
        assert!((model.core.count(a).unwrap() - 10.0).abs() < 1e-12);
        assert!((model.core.count(b).unwrap() - 8.0).abs() < 1e-12);

        // B was fitted more recently: raw still 8, but at now=10 faded B >> faded A.
        model.stream_meta.get_mut(&b).unwrap().obs_at = 10.0;
        model.core.invalidate_threshold_cache();

        let now = 10.0;
        let faded_a = model.faded_count_at(a, now);
        let faded_b = model.faded_count_at(b, now);
        assert!(
            faded_b > faded_a,
            "precondition: faded B ({faded_b}) > faded A ({faded_a})"
        );
        assert!(
            model.core.count(a).unwrap() > model.core.count(b).unwrap(),
            "precondition: raw A > raw B"
        );

        model.fit(now);
        assert!(model.is_active(b), "higher faded count must be active");
        assert!(
            !model.is_active(a),
            "lower faded count must be idle despite higher raw count"
        );
    }

    #[test]
    fn observe_adds_custom_weight() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![1.0, 1.0]),
        };
        let config = SdoStreamConfig::new(2, 1, 0.0, 0, 100.0, 1).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        let obs = model.stream_observer_indices().next().unwrap();
        let before = model.core.count(obs).unwrap();
        model.observe(&[(obs, 0.0)], &[0.0], 1.0, false, 2.5);
        let after = model.core.count(obs).unwrap();
        let factor = model.fading.powf(1.0);
        assert!((after - (before * factor + 2.5)).abs() < 1e-9);
    }
}
