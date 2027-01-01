// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Per-observer density and graph cutoffs from M-Tree kNN / materialised RkNN graphs.
//!
//! - **Density cutoff** = distance to the `x`-th *live* neighbor (complementarity / IPW)
//! - **Graph cutoff** = distance to the `χ`-th *active* neighbor (clustering), only when
//!   [`CutoffConfig::chi`] is `Some`
//!
//! Prefer selective invalidation via [`CutoffCache::on_observers_changed`] after insert/replace
//! (RkNN affected set). Full [`CutoffCache::on_live_changed`] remains for rank-config changes.

use std::collections::HashMap;

use sdo::ObserverIndex;

use crate::model::SdoStreamModel;

/// Cached scalar cutoffs for one observer.
#[derive(Debug, Clone, Copy, Default)]
pub struct ObserverCutoff {
    /// Density cutoff (`x`-th live neighbor distance); `None` if unknown / invalid.
    pub density_cutoff: Option<f64>,
    /// Graph cutoff (`χ`-th active neighbor distance); `None` if unset / unknown.
    pub graph_cutoff: Option<f64>,
    /// Active density cutoff (`x`-th active neighbor); relative outlier score.
    pub active_x_cutoff: Option<f64>,
    /// `live_gen` when `density_cutoff` was computed.
    density_gen: u64,
    /// `active_gen` when active ranks (`graph_cutoff`, `active_x_cutoff`) were computed.
    graph_gen: u64,
}

/// Parameters for density / graph cutoff ranks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutoffConfig {
    /// Density rank `x` among live observers.
    pub x: usize,
    /// Graph rank `χ` among active observers. `None` → no graph cutoff.
    pub chi: Option<usize>,
    /// Active-graph list length for cluster candidates (`χ + buffer`, already clamped).
    ///
    /// `None` → the list is `max(χ, active_x)`. Graph cutoff still reads rank `χ`.
    pub reach: Option<usize>,
    /// Active-density rank for the relative outlier score. `None` → off.
    ///
    /// When set together with `chi` / `reach`, one active kNN of length
    /// `max(χ, reach, active_x)` fills both ranks.
    pub active_x: Option<usize>,
}

impl CutoffConfig {
    /// Active-graph / active-kNN length covering χ and the relative-score rank.
    pub fn active_knn_k(&self) -> Option<usize> {
        let mut k = 0usize;
        for part in [self.chi, self.reach, self.active_x] {
            if let Some(v) = part.filter(|v| *v > 0) {
                k = k.max(v);
            }
        }
        (k > 0).then_some(k)
    }
}

/// Scalar cutoff cache for density and (optional) graph cutoffs.
#[derive(Debug, Clone)]
pub struct CutoffCache {
    config: CutoffConfig,
    per_obs: HashMap<ObserverIndex, ObserverCutoff>,
    /// Bumped on insert / remove / replace (live geometry changed).
    live_gen: u64,
    /// Last `active_epoch` used for graph cutoffs.
    active_gen: u64,
}

impl CutoffCache {
    pub fn new(config: CutoffConfig) -> Self {
        Self {
            config,
            per_obs: HashMap::new(),
            live_gen: 0,
            active_gen: 0,
        }
    }

    pub fn config(&self) -> &CutoffConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: CutoffConfig) {
        self.config = config;
        // Rank changes invalidate every cached value.
        self.live_gen = self.live_gen.wrapping_add(1);
        self.active_gen = 0;
        for entry in self.per_obs.values_mut() {
            entry.density_cutoff = None;
            entry.graph_cutoff = None;
            entry.active_x_cutoff = None;
        }
    }

    pub fn per_obs(&self) -> &HashMap<ObserverIndex, ObserverCutoff> {
        &self.per_obs
    }

    pub fn live_gen(&self) -> u64 {
        self.live_gen
    }

    pub fn active_gen(&self) -> u64 {
        self.active_gen
    }

    /// Live set changed: drop removed observers and invalidate **all** density/graph values.
    ///
    /// Prefer [`Self::on_observers_changed`] after insert/replace when an RkNN affected set
    /// is available.
    pub fn on_live_changed(&mut self, removed: Option<ObserverIndex>) {
        self.live_gen = self.live_gen.wrapping_add(1);
        if let Some(old) = removed {
            self.per_obs.remove(&old);
        }
        for entry in self.per_obs.values_mut() {
            entry.density_cutoff = None;
            entry.graph_cutoff = None;
            entry.active_x_cutoff = None;
        }
    }

    /// Selective live-set update: drop `removed`, clear density/graph only for `affected`.
    ///
    /// Does **not** bump `live_gen`, so warm entries for other observers stay valid.
    pub fn on_observers_changed(
        &mut self,
        removed: Option<ObserverIndex>,
        affected: &[ObserverIndex],
    ) {
        if let Some(old) = removed {
            self.per_obs.remove(&old);
        }
        for &o in affected {
            if let Some(entry) = self.per_obs.get_mut(&o) {
                entry.density_cutoff = None;
                entry.graph_cutoff = None;
                entry.active_x_cutoff = None;
            }
        }
    }

    /// Active set may have changed: invalidate graph cutoffs if `active_epoch` moved.
    pub fn on_active_epoch(&mut self, epoch: u64) {
        if epoch == self.active_gen {
            return;
        }
        self.active_gen = epoch;
        for entry in self.per_obs.values_mut() {
            entry.graph_cutoff = None;
            entry.active_x_cutoff = None;
        }
    }

    /// Invalidate graph cutoffs only for the given observers (selective Active-epoch path).
    pub fn invalidate_graph_for(&mut self, obs: &[ObserverIndex]) {
        for &o in obs {
            if let Some(entry) = self.per_obs.get_mut(&o) {
                entry.graph_cutoff = None;
                entry.active_x_cutoff = None;
            }
        }
    }

    /// Invalidate density cutoffs only for the given observers.
    pub fn invalidate_density_for(&mut self, obs: &[ObserverIndex]) {
        for &o in obs {
            if let Some(entry) = self.per_obs.get_mut(&o) {
                entry.density_cutoff = None;
            }
        }
    }

    /// Drop entries for observers that are no longer live.
    pub fn drop_dead(&mut self, model: &SdoStreamModel) {
        self.per_obs.retain(|obs, _| model.has_observer(*obs));
    }

    /// Density cutoff if finite and `> 0` (computes via M-Tree when missing / stale).
    pub fn density_cutoff(&mut self, model: &SdoStreamModel, obs: ObserverIndex) -> Option<f64> {
        if !model.has_observer(obs) {
            self.per_obs.remove(&obs);
            return None;
        }
        let live_gen = self.live_gen;
        let x = self.config.x;
        let entry = self.per_obs.entry(obs).or_default();
        if entry.density_cutoff.is_some() && entry.density_gen == live_gen {
            return entry.density_cutoff.filter(|d| d.is_finite() && *d > 0.0);
        }
        let value = compute_density(model, obs, x);
        entry.density_cutoff = value;
        entry.density_gen = live_gen;
        value.filter(|d| d.is_finite() && *d > 0.0)
    }

    /// Graph cutoff if finite and `> 0` (requires `chi`; one shared active kNN with `active_x`).
    pub fn graph_cutoff(&mut self, model: &SdoStreamModel, obs: ObserverIndex) -> Option<f64> {
        self.ensure_active_ranks(model, obs)?;
        self.cached_graph(obs)
    }

    /// `x`-th active-neighbor distance for the relative outlier score.
    pub fn active_x_cutoff(&mut self, model: &SdoStreamModel, obs: ObserverIndex) -> Option<f64> {
        self.ensure_active_ranks(model, obs)?;
        self.cached_active_x(obs)
    }

    #[allow(clippy::question_mark)]
    /// Fill graph and active-x cutoffs from one active neighborhood of length `active_knn_k`.
    fn ensure_active_ranks(&mut self, model: &SdoStreamModel, obs: ObserverIndex) -> Option<()> {
        if self.config.active_knn_k().is_none() {
            return None;
        }
        if !model.has_observer(obs) {
            self.per_obs.remove(&obs);
            return None;
        }
        let epoch = model.active_epoch();
        if epoch != self.active_gen {
            self.on_active_epoch(epoch);
        }
        let active_gen = self.active_gen;
        let need_graph = self.config.chi.is_some();
        let need_ax = self.config.active_x.is_some();
        let entry = self.per_obs.entry(obs).or_default();
        let graph_ok =
            !need_graph || (entry.graph_cutoff.is_some() && entry.graph_gen == active_gen);
        let ax_ok = !need_ax || (entry.active_x_cutoff.is_some() && entry.graph_gen == active_gen);
        if graph_ok && ax_ok {
            return Some(());
        }
        let k = self.config.active_knn_k()?;
        let graph_warm = model.core.active_graph_rank_distance(obs, k).is_some();
        let hits = if graph_warm {
            None
        } else {
            model.knn_active_from_observer(obs, k, false)
        };
        if need_graph {
            let chi = self.config.chi.unwrap_or(0);
            entry.graph_cutoff = if graph_warm {
                model
                    .core
                    .active_graph_rank_distance(obs, chi)
                    .filter(|d| d.is_finite() && *d > 0.0)
            } else {
                hits.as_ref().and_then(|h| rank_distance(h, chi))
            };
        }
        if need_ax {
            let ax = self.config.active_x.unwrap_or(0);
            entry.active_x_cutoff = if graph_warm {
                model
                    .core
                    .active_graph_rank_distance(obs, ax)
                    .filter(|d| d.is_finite() && *d > 0.0)
            } else {
                hits.as_ref().and_then(|h| rank_distance(h, ax))
            };
        }
        entry.graph_gen = active_gen;
        Some(())
    }

    /// Cached density without recompute (`None` if missing / stale / invalid).
    pub fn cached_density(&self, obs: ObserverIndex) -> Option<f64> {
        let entry = self.per_obs.get(&obs)?;
        if entry.density_gen != self.live_gen {
            return None;
        }
        entry.density_cutoff.filter(|d| d.is_finite() && *d > 0.0)
    }

    /// Cached graph without recompute (`None` if missing / stale / invalid).
    pub fn cached_graph(&self, obs: ObserverIndex) -> Option<f64> {
        if self.config.chi.is_none() {
            return None;
        }
        let entry = self.per_obs.get(&obs)?;
        if entry.graph_gen != self.active_gen {
            return None;
        }
        entry.graph_cutoff.filter(|d| d.is_finite() && *d > 0.0)
    }

    /// Cached active-x cutoff without recompute.
    pub fn cached_active_x(&self, obs: ObserverIndex) -> Option<f64> {
        if self.config.active_x.is_none() {
            return None;
        }
        let entry = self.per_obs.get(&obs)?;
        if entry.graph_gen != self.active_gen {
            return None;
        }
        entry.active_x_cutoff.filter(|d| d.is_finite() && *d > 0.0)
    }

    /// Ensure density cutoffs for every live observer.
    pub fn ensure_densities(&mut self, model: &SdoStreamModel) {
        self.drop_dead(model);
        let live: Vec<_> = model.observer_indices();
        for obs in live {
            let _ = self.density_cutoff(model, obs);
        }
    }

    /// Ensure graph and active-x cutoffs for every currently active observer.
    pub fn ensure_active_graphs(&mut self, model: &SdoStreamModel) {
        self.drop_dead(model);
        self.on_active_epoch(model.active_epoch());
        let actives: Vec<_> = model.active_observer_indices();
        for obs in actives {
            let _ = self.ensure_active_ranks(model, obs);
        }
    }
}

fn compute_density(model: &SdoStreamModel, obs: ObserverIndex, x: usize) -> Option<f64> {
    if x == 0 {
        return None;
    }
    if let Some(d) = model.core.live_graph_rank_distance(obs, x) {
        return Some(d);
    }
    let hits = model.knn_from_observer(obs, x, false)?;
    rank_distance(&hits, x)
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
    if d.is_finite() && d > 0.0 {
        Some(d)
    } else {
        None
    }
}

/// Median of `values` (empty → `0.0`).
pub fn median_f64(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| sdo::cmp_f64(*a, *b));
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SdoStreamConfig;
    use crate::init::{InitialCounts, InitialModelSpec, InitialPoints};
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;

    #[test]
    fn median_odd_even() {
        let mut odd = vec![3.0, 1.0, 2.0];
        assert!((median_f64(&mut odd) - 2.0).abs() < 1e-12);
        let mut even = vec![4.0, 1.0, 2.0, 3.0];
        assert!((median_f64(&mut even) - 2.5).abs() < 1e-12);
    }

    #[test]
    fn density_is_xth_live_distance() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(4, 2, 0.0, 0, 10.0, 1).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        let mut cache = CutoffCache::new(config.density_cutoff_config());
        let at0 = model
            .observer_indices()
            .into_iter()
            .find(|&o| model.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        let d = cache.density_cutoff(&model, at0).unwrap();
        assert!((d - 2.0).abs() < 1e-6, "density={d}");
    }

    #[test]
    fn graph_is_chi_th_active_distance() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(4, 2, 0.0, 0, 10.0, 1).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.fit(0.0);
        let mut cache = CutoffCache::new(CutoffConfig {
            x: 2,
            chi: Some(3),
            reach: None,
            active_x: None,
        });
        let at0 = model
            .observer_indices()
            .into_iter()
            .find(|&o| model.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        let g = cache.graph_cutoff(&model, at0).unwrap();
        assert!((g - 3.0).abs() < 1e-5, "graph_cutoff={g}");
    }

    #[test]
    fn selective_invalidate_keeps_unrelated_density() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 10.0, 20.0, 30.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(4, 2, 0.0, 0, 10.0, 1)
            .with_initial(initial)
            .with_importance_weighted_sampling(true);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.refresh_density();
        let far = model
            .observer_indices()
            .into_iter()
            .find(|&o| {
                model
                    .coords(o)
                    .map(|c| (c[0] - 30.0).abs() < 1e-9)
                    .unwrap_or(false)
            })
            .unwrap();
        let near = model
            .observer_indices()
            .into_iter()
            .find(|&o| model.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        let before = model.density_cache().unwrap().cached_density(far).unwrap();
        // Replace near observer; far density should remain cached under selective invalidate.
        let _ = model.replace(near, &[0.5], 1.0).unwrap();
        let after = model.density_cache().unwrap().cached_density(far);
        assert_eq!(after, Some(before));
    }
}
