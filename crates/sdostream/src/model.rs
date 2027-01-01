// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use std::collections::HashMap;
use std::sync::RwLock;

use rand_chacha::ChaCha8Rng;
use sdo::{
    observer_gt, ActiveCutoff, DuplicateKey, ObserverHandle, ObserverIndex, SdoError, SdoModel,
};

use crate::complementarity::ComplementarityRatioAgg;
use crate::config::{OutlierScoreMode, SdoStreamConfig};
use crate::cutoff::CutoffCache;
use crate::error::{Result, SdoStreamError};
use crate::observer::{batch_age, faded_age, faded_obs_count, StreamMeta};
use crate::rank_cache::RankCache;

/// First still-live observer from a previous kNN result (M-Tree seed hint).
pub fn seed_from_nearest(
    nearest: &[(ObserverIndex, f64)],
    is_live: impl Fn(ObserverIndex) -> bool,
) -> Option<ObserverIndex> {
    nearest
        .iter()
        .find_map(|&(obs, _)| is_live(obs).then_some(obs))
}

fn rank_distance(hits: &[(ObserverIndex, f64)], rank: usize) -> Option<f64> {
    if rank == 0 || hits.is_empty() {
        return None;
    }
    let (_, d) = if hits.len() >= rank {
        hits[rank - 1]
    } else {
        *hits.last()?
    };
    (d.is_finite() && d > 0.0).then_some(d)
}

/// Dynamic streaming SDO model: [`SdoModel`] core plus fading and per-observer times.
pub struct SdoStreamModel {
    pub(crate) core: SdoModel,
    pub(crate) stream_meta: HashMap<ObserverIndex, StreamMeta>,
    pub(crate) fading: f64,
    rank_cache: RwLock<RankCache>,
    /// Scalar density / graph cutoff cache.
    ///
    /// Allocated when complementarity IPW is enabled, and/or when clustering enables graph
    /// ranks via [`Self::enable_cutoff_cache`] / [`Self::set_cutoff_config`].
    cutoff: Option<CutoffCache>,
    outlier: OutlierSettings,
}

/// Copied scoring parameters so predict can run without the stream config object.
#[derive(Debug, Clone, Copy)]
pub struct OutlierSettings {
    pub mode: OutlierScoreMode,
    pub absolute_agg: ComplementarityRatioAgg,
    pub relative_agg: ComplementarityRatioAgg,
    /// `γ = artanh(outlier_ref_prob) / outlier_ref_ratio`.
    pub relative_scale: f64,
}

impl OutlierSettings {
    pub fn from_config(config: &SdoStreamConfig) -> Self {
        let prob = config
            .outlier_ref_prob
            .clamp(f64::MIN_POSITIVE, 1.0 - f64::EPSILON);
        let ratio = config.outlier_ref_ratio.max(f64::MIN_POSITIVE);
        Self {
            mode: config.outlier_score_mode,
            absolute_agg: config.absolute_outlier_agg,
            relative_agg: config.relative_outlier_agg,
            relative_scale: prob.atanh() / ratio,
        }
    }

    /// Neighbors required: `ceil(x/2)` only for an absolute median with no relative score.
    pub fn neighbor_need(&self, x: usize) -> usize {
        if self.mode == OutlierScoreMode::Absolute
            && self.absolute_agg == ComplementarityRatioAgg::Median
        {
            sdo::median_active_count(x)
        } else {
            x
        }
    }
}

impl SdoStreamModel {
    /// Empty model (no observers yet); hyperparameters from `config`.
    pub fn new(config: &SdoStreamConfig) -> Self {
        let cutoff = (config.uses_complementarity() || config.uses_relative_outlier())
            .then(|| CutoffCache::new(config.density_cutoff_config()));
        Self {
            core: SdoModel::new(&config.base),
            stream_meta: HashMap::new(),
            fading: config.fading(),
            rank_cache: RwLock::new(RankCache::new()),
            cutoff,
            outlier: OutlierSettings::from_config(config),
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
            sdo::cmp_f64(cb, ca).then_with(|| a.cmp(&b))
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
    /// Prefer this when the active cutoff may be cold (e.g. mid-sampling after replace);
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
            // Use faded stream actives, not batch raw-count [`SdoModel::is_active`].
            let actives = self.active_observer_indices();
            self.core.sync_active_knn_graph_members(actives.into_iter());
        }
    }

    /// k-nearest live observers. `seed` is an optional nearby observer for M-Tree pruning.
    pub fn knn(
        &self,
        point: &[f64],
        k_neighbors: usize,
        seed: Option<ObserverIndex>,
    ) -> Vec<(ObserverIndex, f64)> {
        self.core.knn(point, k_neighbors, seed)
    }

    /// k-nearest **active** observers (stream faded cutoff). Optional `seed` for pruning.
    pub fn knn_active(
        &self,
        point: &[f64],
        k_neighbors: usize,
        seed: Option<ObserverIndex>,
    ) -> Vec<(ObserverIndex, f64)> {
        self.core
            .knn_filtered(point, k_neighbors, seed, |obs| self.is_active(obs))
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

    /// Batched k-NN from stored observers. Result length matches `obs`; unknown → `None`.
    pub fn knn_from_observer_batch(
        &self,
        obs: &[ObserverIndex],
        k_neighbors: usize,
        include_self: bool,
    ) -> Vec<Option<Vec<(ObserverIndex, f64)>>> {
        self.core
            .knn_from_observer_batch(obs, k_neighbors, include_self)
    }

    /// k-nearest **active** observers from a stored observer (after [`Self::fit`]).
    pub fn knn_active_from_observer(
        &self,
        obs: ObserverIndex,
        k_neighbors: usize,
        include_self: bool,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.core
            .knn_filtered_from_observer(obs, k_neighbors, include_self, |idx| self.is_active(idx))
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

    /// Distance from an external point to a live observer (needle ε = 0).
    pub fn distance_point_to_observer(&self, point: &[f64], obs: ObserverIndex) -> Option<f64> {
        self.core.distance_point_to_observer(point, obs)
    }

    /// Forward Active-graph neighbors (up to `limit`), if the Active RkNN graph is warm.
    pub fn active_graph_neighbors(
        &self,
        obs: ObserverIndex,
        limit: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.core.active_graph_neighbors(obs, limit)
    }

    /// Batched Active-graph neighbors. Result length matches `obs`; unknown / cold graph → `None`.
    pub fn active_graph_neighbors_batch(
        &self,
        obs: &[ObserverIndex],
        limit: usize,
    ) -> Vec<Option<Vec<(ObserverIndex, f64)>>> {
        self.core.active_graph_neighbors_batch(obs, limit)
    }

    /// Forward All-Live-graph neighbors (up to `limit`), if the Live RkNN graph is warm.
    pub fn live_graph_neighbors(
        &self,
        obs: ObserverIndex,
        limit: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        self.core.live_graph_neighbors(obs, limit)
    }

    /// Whether a [`CutoffCache`] is allocated.
    pub fn has_density_cache(&self) -> bool {
        self.cutoff.is_some()
    }

    /// Allocate or replace the cutoff cache (used by clustering to enable `chi`).
    pub fn outlier_settings(&self) -> OutlierSettings {
        self.outlier
    }

    pub fn set_outlier_settings(&mut self, settings: OutlierSettings) {
        self.outlier = settings;
    }

    pub fn enable_cutoff_cache(&mut self, config: crate::cutoff::CutoffConfig) {
        if let Some(k) = config.active_knn_k() {
            self.core.enable_active_knn_graph(k);
        }
        self.cutoff = Some(CutoffCache::new(config));
    }

    /// Update cutoff config in place (e.g. set `chi` from clust).
    pub fn set_cutoff_config(&mut self, config: crate::cutoff::CutoffConfig) {
        if let Some(k) = config.active_knn_k() {
            self.core.enable_active_knn_graph(k);
        }
        match self.cutoff.as_mut() {
            Some(cache) => cache.set_config(config),
            None => self.cutoff = Some(CutoffCache::new(config)),
        }
    }

    /// Collect RkNN-affected observers for a live-set mutation (before erase / after insert).
    ///
    /// Gathers observers whose live or active graph rank may change when `obs` is removed or
    /// inserted. Uses `rknn_from_observer` (identity ε) so the stored entry's ε is matched — a
    /// needle `rknn(coords)` with ε=0 would miss victims.
    ///
    /// When `include_self` is true, `obs` itself is included in the affected set.
    fn cutoff_affected(&self, obs: ObserverIndex, include_self: bool) -> Vec<ObserverIndex> {
        let x = self.x();
        let mut affected = if include_self { vec![obs] } else { Vec::new() };
        if let Some(hits) = self.core.rknn_from_observer(obs, x) {
            for (o, _) in hits {
                if !affected.contains(&o) {
                    affected.push(o);
                }
            }
        }
        if let Some(k) = self.cutoff.as_ref().and_then(|c| c.config().active_knn_k()) {
            if let Some(hits) = self.core.rknn_active_from_observer(obs, k) {
                for (o, _) in hits {
                    if !affected.contains(&o) {
                        affected.push(o);
                    }
                }
            }
        }
        affected
    }

    /// Collect RkNN-affected observers before erasing `removed`.
    fn cutoff_affected_for_erase(&self, removed: ObserverIndex) -> Vec<ObserverIndex> {
        self.cutoff_affected(removed, false)
    }

    /// Collect RkNN-affected observers after inserting `new_obs` (includes `new_obs` itself).
    fn cutoff_affected_for_insert(&self, new_obs: ObserverIndex) -> Vec<ObserverIndex> {
        self.cutoff_affected(new_obs, true)
    }

    /// Ensure density cutoffs are cached for every live observer. No-op without a cache.
    pub fn refresh_density(&mut self) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        cache.ensure_densities(self);
        self.cutoff = Some(cache);
    }

    /// Density cutoff (x-th other live neighbor). Uses cache when warm; else M-Tree.
    ///
    /// Does **not** write through to the cache on miss — prefer [`Self::ensure_model_density`]
    /// on the sampling hot path so lazy invalidation can warm entries.
    pub fn model_density(&self, obs: ObserverIndex) -> Option<f64> {
        if let Some(d) = self.cutoff.as_ref().and_then(|c| c.cached_density(obs)) {
            return Some(d);
        }
        let x = self.x();
        if x == 0 {
            return None;
        }
        let hits = self.knn_from_observer(obs, x, false)?;
        rank_distance(&hits, x)
    }

    /// Lazy density cutoff: cache hit or compute + store via [`CutoffCache::density_cutoff`].
    ///
    /// Returns `None` when no cutoff cache is allocated.
    pub fn ensure_model_density(&mut self, obs: ObserverIndex) -> Option<f64> {
        let mut cache = self.cutoff.take()?;
        let d = cache.density_cutoff(self, obs);
        self.cutoff = Some(cache);
        d
    }

    /// Graph cutoff (χ-th active neighbor); `None` if graph ranks are disabled / missing.
    pub fn model_graph_cutoff(&self, obs: ObserverIndex) -> Option<f64> {
        if let Some(d) = self.cutoff.as_ref().and_then(|c| c.cached_graph(obs)) {
            return Some(d);
        }
        let chi = self.cutoff.as_ref()?.config().chi?;
        if chi == 0 || !self.is_active_or_false(obs) {
            return None;
        }
        let hits = self.knn_active_from_observer(obs, chi, false)?;
        rank_distance(&hits, chi)
    }

    /// Graph cutoffs for `obs`. Result length matches `obs`; same rules as [`Self::model_graph_cutoff`].
    ///
    /// After [`Self::ensure_active_graph_cutoffs`] this is a cache read. Cold misses fall back to
    /// one active kNN per observer. `chi` is accepted for the refresh call site; ranks still come
    /// from the cutoff cache / `model_graph_cutoff` path.
    pub fn model_graph_cutoffs_batch(&self, obs: &[ObserverIndex], chi: usize) -> Vec<Option<f64>> {
        if chi == 0 {
            return vec![None; obs.len()];
        }
        obs.iter().map(|&o| self.model_graph_cutoff(o)).collect()
    }

    /// Fill / refresh a single graph cutoff in the cache.
    pub fn ensure_graph_cutoff(&mut self, obs: ObserverIndex) -> Option<f64> {
        let mut cache = self.cutoff.take()?;
        let d = cache.graph_cutoff(self, obs);
        self.cutoff = Some(cache);
        d
    }

    /// Read-only active-x cutoff (cache, else one active kNN). `None` if the rank is off.
    pub fn model_active_x_cutoff(&self, obs: ObserverIndex) -> Option<f64> {
        if let Some(d) = self.cutoff.as_ref().and_then(|c| c.cached_active_x(obs)) {
            return Some(d);
        }
        let ax = self.cutoff.as_ref()?.config().active_x?;
        if ax == 0 || !self.is_active_or_false(obs) {
            return None;
        }
        if let Some(d) = self.core.active_graph_rank_distance(obs, ax) {
            return (d.is_finite() && d > 0.0).then_some(d);
        }
        let hits = self.knn_active_from_observer(obs, ax, false)?;
        rank_distance(&hits, ax)
    }

    /// Fill active ranks (graph χ and active-x) for every active observer.
    pub fn ensure_active_outlier_cutoffs(&mut self) {
        self.ensure_active_graph_cutoffs();
    }

    /// Ensure graph cutoffs for all active observers (after [`Self::fit`]).
    pub fn ensure_active_graph_cutoffs(&mut self) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        cache.ensure_active_graphs(self);
        self.cutoff = Some(cache);
    }

    pub fn density_cache(&self) -> Option<&CutoffCache> {
        self.cutoff.as_ref()
    }

    pub fn cutoff_cache_mut(&mut self) -> Option<&mut CutoffCache> {
        self.cutoff.as_mut()
    }

    fn with_cutoff_mut(&mut self, f: impl FnOnce(&mut CutoffCache, &SdoStreamModel)) {
        let mut cache = match self.cutoff.take() {
            Some(c) => c,
            None => return,
        };
        f(&mut cache, self);
        self.cutoff = Some(cache);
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
        let affected = self.cutoff_affected_for_insert(handle.observer_index);
        self.with_cutoff_mut(|cache, _model| {
            cache.on_observers_changed(None, &affected);
        });
        Ok(handle)
    }

    /// Replace `worst` with `coords`.
    ///
    /// Returns the new handle and the RkNN-affected observer set used for selective cutoff
    /// invalidation (erase victims ∪ insert victims ∪ new observer).
    pub fn replace(
        &mut self,
        worst: ObserverIndex,
        coords: &[f64],
        now: f64,
    ) -> std::result::Result<(ObserverHandle, Vec<ObserverIndex>), DuplicateKey> {
        let mut affected = self.cutoff_affected_for_erase(worst);
        self.core.remove_observer(worst);
        self.stream_meta.remove(&worst);
        self.rank_cache
            .write()
            .expect("rank cache lock")
            .on_remove(worst);
        let handle = self
            .core
            .insert_observer(coords.to_vec(), 1.0, &now.to_bits())?;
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
        for o in self.cutoff_affected_for_insert(handle.observer_index) {
            if !affected.contains(&o) {
                affected.push(o);
            }
        }
        self.with_cutoff_mut(|cache, _model| {
            cache.on_observers_changed(Some(worst), &affected);
        });
        Ok((handle, affected))
    }

    /// Apply fit from a fresh `nearest` list; updates **obs_count** only (not `age`).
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
        let seed = seed_from_nearest(nearest, |obs| self.has_observer(obs));
        let fresh;
        let to_observe = if nearest.len() < x {
            fresh = if fit_only {
                self.knn(point, x, seed)
            } else {
                self.fit(now);
                self.knn_active(point, x, seed)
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
            .with_importance_weighted_observe(false)
            .with_outlier_score_mode(crate::config::OutlierScoreMode::Absolute);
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
