//! Per-observer nearest lists shared by density and graph cutoffs.
//!
//! # One list, two cutoffs
//!
//! Each live observer owns a single distance-sorted [`ObserverCutoff::nearest`] list.
//! From that list we derive:
//! - **Density cutoff** = distance to the `x`-th *live* neighbor (complementarity / IPW)
//! - **Graph cutoff** = distance to the `χ`-th *active* neighbor (clustering DFS), only when
//!   [`CutoffConfig::chi`] is `Some`
//!
//! # Soft vs hard conditions
//!
//! Soft targets are what we *aim for* when building or repairing a list.
//! Hard conditions are what make a list *valid*. Soft shortfall alone does not invalidate.
//!
//! | # | Hard (valid) | Soft (build/repair target) | When |
//! |---|--------------|----------------------------|------|
//! | 1 | `χ` nearest actives in list | `χ + chi_safeguard.max(1)` actives | only if `chi` set |
//! | 2 | `x` nearest lives in list | `x + x_safeguard` lives | always |
//! | 3 | everyone with `d ≤ global` | everyone with `d ≤ global·(1+ε)` | when global ready |
//!
//! # Events
//!
//! - **Sampling insert/remove**: incremental; removed neighbors stay as `for_removal` until
//!   batch end (they still set `max_distance` for safe inserts, but do not count as live).
//! - **Fit / active flips**: validate hard conditions; repair invalid lists; recompute graph cutoffs.
//! - **Global change**: do not eagerly repair; check hard 3 lazily when a cutoff is needed.
//!
//! Global median computation ([`CutoffCache::recompute_global`]) is intentionally separate
//! from nearest repair.

use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;

use crate::model::SdoStreamModel;

/// One neighbor entry in a nearest list (mtree metric distance).
#[derive(Debug, Clone, PartialEq)]
pub struct NearestNeighbor {
    pub obs: ObserverIndex,
    /// `d_metric = Euclidean + |ε_a − ε_b|` (same as M-Tree kNN).
    pub dist: f64,
    /// Marked during a sampling batch after the observer was removed/replaced.
    /// Still contributes to `max_distance` so inserts stay conservative; does **not**
    /// count as live for hard/soft rank conditions.
    pub for_removal: bool,
}

/// Per-observer nearest list plus cached cutoffs derived from it.
#[derive(Debug, Clone)]
pub struct ObserverCutoff {
    /// Distance-ascending neighbors (metric distances).
    pub nearest: Vec<NearestNeighbor>,
    /// Cached density cutoff (`x`-th live neighbor distance).
    pub density_cutoff: f64,
    /// Cached graph cutoff (`χ`-th active neighbor distance); `0.0` if `chi` is unset.
    pub graph_cutoff: f64,
}

impl ObserverCutoff {
    /// Largest distance currently in the list (including `for_removal` entries).
    pub fn max_distance(&self) -> Option<f64> {
        self.nearest.last().map(|n| n.dist)
    }
}

/// Parameters controlling soft/hard nearest-list conditions.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoffConfig {
    /// Density rank `x` (hard live count).
    pub x: usize,
    /// Extra live neighbors beyond `x` for soft 2 (`density_rank_safeguard`).
    pub x_safeguard: usize,
    /// Graph rank `χ`. `None` → pure stream: condition 1 is skipped.
    pub chi: Option<usize>,
    /// Extra active neighbors beyond `χ` (`nearest_chi_safeguard`). Soft 1 uses `.max(1)`.
    pub chi_safeguard: usize,
    /// Radius factor `ε ≥ 0` for soft 3 ball: `global · (1 + ε)`.
    pub radius_safeguard: f64,
}

impl CutoffConfig {
    /// Soft 2 target: `x + max(1, x_safeguard)` live neighbors.
    pub fn soft_live_need(&self) -> usize {
        self.x.saturating_add(self.x_safeguard.max(1))
    }

    /// Hard 2: need `x` live neighbors.
    pub fn hard_live_need(&self) -> usize {
        self.x
    }

    /// Soft 1 target: `χ + max(1, chi_safeguard)` actives, or `None` if graph is off.
    pub fn soft_active_need(&self) -> Option<usize> {
        self.chi
            .map(|chi| chi.saturating_add(self.chi_safeguard.max(1)))
    }

    /// Hard 1: need `χ` actives when graph is enabled.
    pub fn hard_active_need(&self) -> Option<usize> {
        self.chi
    }

    /// Soft 3: need `global · (1 + ε)` coverage radius.
    pub fn soft_cover_radius(&self, global: f64) -> f64 {
        global * (1.0 + self.radius_safeguard)
    }

    /// Hard 3: need `global` coverage radius.
    pub fn hard_cover_radius(&self, global: f64) -> f64 {
        global
    }
}

/// Shared nearest-list cache for density and (optional) graph cutoffs.
#[derive(Debug, Clone)]
pub struct CutoffCache {
    config: CutoffConfig,
    per_obs: HashMap<ObserverIndex, ObserverCutoff>,
    /// Lagged median of density cutoffs (stream) or graph cutoffs (when `chi` set).
    global: f64,
    global_ready: bool,
    /// `active_epoch` last seen after a fit-side validation.
    seen_epoch: u64,
}

impl CutoffCache {
    pub fn new(config: CutoffConfig) -> Self {
        Self {
            config,
            per_obs: HashMap::new(),
            global: 0.0,
            global_ready: false,
            seen_epoch: 0,
        }
    }

    pub fn config(&self) -> &CutoffConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: CutoffConfig) {
        self.config = config;
    }

    pub fn global(&self) -> f64 {
        self.global
    }

    pub fn global_ready(&self) -> bool {
        self.global_ready
    }

    pub fn lagged_global(&self) -> (f64, bool) {
        (self.global, self.global_ready)
    }

    pub fn commit_global(&mut self, global_new: f64) {
        self.global = global_new;
        self.global_ready = true;
    }

    pub fn seen_epoch(&self) -> u64 {
        self.seen_epoch
    }

    pub fn set_seen_epoch(&mut self, epoch: u64) {
        self.seen_epoch = epoch;
    }

    pub fn per_obs(&self) -> &HashMap<ObserverIndex, ObserverCutoff> {
        &self.per_obs
    }

    /// Density cutoff if finite and `> 0`.
    pub fn density_cutoff(&self, obs: ObserverIndex) -> Option<f64> {
        let d = self.per_obs.get(&obs)?.density_cutoff;
        if d.is_finite() && d > 0.0 {
            Some(d)
        } else {
            None
        }
    }

    /// Graph cutoff if finite and `> 0` (requires `chi`).
    pub fn graph_cutoff(&self, obs: ObserverIndex) -> Option<f64> {
        if self.config.chi.is_none() {
            return None;
        }
        let d = self.per_obs.get(&obs)?.graph_cutoff;
        if d.is_finite() && d > 0.0 {
            Some(d)
        } else {
            None
        }
    }

    pub fn nearest(&self, obs: ObserverIndex) -> Option<&[NearestNeighbor]> {
        Some(&self.per_obs.get(&obs)?.nearest)
    }

    /// Up to `n` live (non-`for_removal`) neighbors as `(obs, dist)` pairs.
    pub fn live_nearest_prefix(
        &self,
        obs: ObserverIndex,
        n: usize,
    ) -> Option<Vec<(ObserverIndex, f64)>> {
        let nearest = &self.per_obs.get(&obs)?.nearest;
        if nearest.is_empty() || n == 0 {
            return None;
        }
        let out: Vec<_> = nearest
            .iter()
            .filter(|e| !e.for_removal)
            .take(n)
            .map(|e| (e.obs, e.dist))
            .collect();
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    /// Median of the cutoffs that define coverage `global` (graph if `chi`, else density).
    pub fn median_cutoff(&self, model: &SdoStreamModel) -> f64 {
        let mut values: Vec<f64> = if self.config.chi.is_some() {
            model
                .observer_indices()
                .into_iter()
                .filter(|&o| model.is_active_or_false(o))
                .filter_map(|o| self.per_obs.get(&o).map(|c| c.graph_cutoff))
                .filter(|d| d.is_finite() && *d > 0.0)
                .collect()
        } else {
            model
                .observer_indices()
                .into_iter()
                .filter_map(|o| self.per_obs.get(&o).map(|c| c.density_cutoff))
                .filter(|d| d.is_finite() && *d > 0.0)
                .collect()
        };
        median_f64(&mut values)
    }

    /// Recompute and commit lagged global from current cutoffs. Does **not** repair lists.
    pub fn recompute_global(&mut self, model: &SdoStreamModel) {
        self.global = self.median_cutoff(model);
        self.global_ready = true;
    }

    /// Truncate a nearest list (tests / repair experiments).
    pub fn shrink_nearest(&mut self, model: &SdoStreamModel, obs: ObserverIndex, keep: usize) {
        if let Some(cutoff) = self.per_obs.get_mut(&obs) {
            cutoff.nearest.truncate(keep);
            recompute_cutoffs_for(cutoff, |o| model.is_active_or_false(o), &self.config);
        }
    }

    // --- lifecycle -----------------------------------------------------------

    /// Ensure every live observer has a nearest list (cold start / first use).
    ///
    /// If global is not ready yet: seed lists → cutoffs → `recompute_global` → rebuild with ball.
    pub fn ensure_initialized(&mut self, model: &SdoStreamModel) {
        let live: Vec<_> = model.observer_indices().into_iter().collect();
        if live.is_empty() {
            return;
        }

        if !self.global_ready {
            for &obs in &live {
                if !self.per_obs.contains_key(&obs) {
                    let nearest = self.build_nearest(model, obs, BuildMode::SeedOnly);
                    let mut entry = ObserverCutoff {
                        nearest,
                        density_cutoff: 0.0,
                        graph_cutoff: 0.0,
                    };
                    recompute_cutoffs_for(
                        &mut entry,
                        |o| model.is_active_or_false(o),
                        &self.config,
                    );
                    self.per_obs.insert(obs, entry);
                }
            }
            self.recompute_global(model);
            // Second pass: soft coverage ball with the seeded global.
            for &obs in &live {
                let nearest = self.build_nearest(model, obs, BuildMode::Full);
                let mut entry = ObserverCutoff {
                    nearest,
                    density_cutoff: 0.0,
                    graph_cutoff: 0.0,
                };
                recompute_cutoffs_for(&mut entry, |o| model.is_active_or_false(o), &self.config);
                self.per_obs.insert(obs, entry);
            }
            self.recompute_global(model);
            self.seen_epoch = model.active_epoch();
            return;
        }

        for &obs in &live {
            if !self.per_obs.contains_key(&obs) {
                self.insert_built(model, obs, BuildMode::Full);
            }
        }
        self.drop_dead(model);
    }

    /// Sampling: build nearest for `new_obs`, propagate into other lists, mark `replaced`.
    pub fn on_insert(
        &mut self,
        model: &SdoStreamModel,
        new_obs: ObserverIndex,
        replaced: Option<ObserverIndex>,
    ) {
        self.ensure_initialized(model);

        // 1) Own nearest list for the newcomer.
        self.insert_built(model, new_obs, BuildMode::Full);

        // Distances already known from the new observer's list (and metric helper).
        let new_nearest: Vec<(ObserverIndex, f64)> = self
            .per_obs
            .get(&new_obs)
            .map(|c| {
                c.nearest
                    .iter()
                    .filter(|e| !e.for_removal)
                    .map(|e| (e.obs, e.dist))
                    .collect()
            })
            .unwrap_or_default();
        let dist_lookup: HashMap<ObserverIndex, f64> = new_nearest.iter().copied().collect();

        // 2) Propagate: new_obs joins another's list iff d < max_distance(other).
        let others: Vec<ObserverIndex> = self
            .per_obs
            .keys()
            .copied()
            .filter(|&o| o != new_obs && Some(o) != replaced)
            .collect();

        for other in others {
            let Some(entry) = self.per_obs.get_mut(&other) else {
                continue;
            };
            if entry.nearest.iter().any(|e| e.obs == new_obs) {
                continue;
            }
            let thresh = match entry.max_distance() {
                Some(d) => d,
                // Empty list: accept anything (will be repaired if hard fails).
                None => f64::INFINITY,
            };
            let d = dist_lookup
                .get(&other)
                .copied()
                .or_else(|| model.distance_between(other, new_obs));
            let Some(d) = d else {
                continue;
            };
            if d < thresh {
                entry.nearest.push(NearestNeighbor {
                    obs: new_obs,
                    dist: d,
                    for_removal: false,
                });
                entry.nearest.sort_by(nearest_cmp);
                recompute_cutoffs_for(entry, |o| model.is_active_or_false(o), &self.config);
            }
        }

        // 3) Replaced observer: mark for_removal everywhere (still caps max_distance).
        if let Some(old) = replaced {
            self.mark_for_removal(old);
            self.per_obs.remove(&old);
        }
    }

    /// Mark `removed` as `for_removal` in every remaining list (sampling batch).
    pub fn on_remove_mark(&mut self, removed: ObserverIndex) {
        self.mark_for_removal(removed);
        self.per_obs.remove(&removed);
    }

    /// End of sampling batch: drop `for_removal` entries, repair any hard violations.
    pub fn end_sampling_batch(&mut self, model: &SdoStreamModel) {
        for entry in self.per_obs.values_mut() {
            let before = entry.nearest.len();
            entry.nearest.retain(|e| !e.for_removal);
            if entry.nearest.len() != before {
                recompute_cutoffs_for(entry, |o| model.is_active_or_false(o), &self.config);
            }
        }
        self.repair_invalid(model, RepairMode::AfterSampling);
        #[cfg(feature = "cutoff_debug")]
        crate::cutoff_debug::validate_cache(self, model, self.global_ready.then_some(self.global));
    }

    /// After fit / active-set change: recompute graph cutoffs, validate hard, repair.
    pub fn ensure_valid_after_fit(&mut self, model: &SdoStreamModel) {
        self.ensure_initialized(model);
        self.drop_dead(model);

        // Active flips can change graph cutoff without changing list membership.
        for entry in self.per_obs.values_mut() {
            recompute_cutoffs_for(entry, |o| model.is_active_or_false(o), &self.config);
        }

        self.repair_invalid(model, RepairMode::AfterFit);
        self.seen_epoch = model.active_epoch();
        #[cfg(feature = "cutoff_debug")]
        crate::cutoff_debug::validate_cache(self, model, self.global_ready.then_some(self.global));
    }

    /// Lazy readiness for reads: initialize, optionally check hard 3 after global change.
    pub fn ensure_ready(&mut self, model: &SdoStreamModel) {
        self.ensure_initialized(model);
        if self.global_ready {
            self.repair_invalid(model, RepairMode::LazyGlobal);
        }
    }

    /// Validate/repair Hard 1–3 against an explicit coverage `global` (e.g. before DFS
    /// that will use that radius). Leaves [`Self::global`] set to `global`.
    ///
    /// Used when the DFS radius adopts a **larger** median than the lagged value:
    /// Hard 3 becomes stricter, so nearest lists must grow before edges are walked.
    pub fn ensure_valid_for_global(&mut self, model: &SdoStreamModel, global: f64) {
        self.global = global;
        self.global_ready = true;
        self.repair_invalid(model, RepairMode::LazyGlobal);
        #[cfg(feature = "cutoff_debug")]
        crate::cutoff_debug::validate_cache(self, model, Some(global));
    }

    // --- internals -----------------------------------------------------------

    fn mark_for_removal(&mut self, removed: ObserverIndex) {
        for entry in self.per_obs.values_mut() {
            for e in &mut entry.nearest {
                if e.obs == removed {
                    e.for_removal = true;
                }
            }
        }
    }

    fn drop_dead(&mut self, model: &SdoStreamModel) {
        let live: HashSet<_> = model.observer_indices().into_iter().collect();
        self.per_obs.retain(|obs, _| live.contains(obs));
        for entry in self.per_obs.values_mut() {
            entry
                .nearest
                .retain(|e| live.contains(&e.obs) || e.for_removal);
        }
    }

    fn insert_built(&mut self, model: &SdoStreamModel, obs: ObserverIndex, mode: BuildMode) {
        let nearest = self.build_nearest(model, obs, mode);
        let mut entry = ObserverCutoff {
            nearest,
            density_cutoff: 0.0,
            graph_cutoff: 0.0,
        };
        recompute_cutoffs_for(&mut entry, |o| model.is_active_or_false(o), &self.config);
        self.per_obs.insert(obs, entry);
    }

    /// Build a fresh nearest list.
    ///
    /// Full mode:
    /// 1. All neighbors with `d ≤ global` (or seed kNN if no global / SeedOnly)
    /// 2. Soft 1: missing actives beyond `max(nearest)`
    /// 3. Soft 2: missing lives beyond `max(nearest)`
    fn build_nearest(
        &self,
        model: &SdoStreamModel,
        obs: ObserverIndex,
        mode: BuildMode,
    ) -> Vec<NearestNeighbor> {
        let mut nearest = Vec::new();

        match mode {
            BuildMode::SeedOnly => {
                // No reliable global yet: pull enough neighbors for soft rank targets.
                let need = self
                    .config
                    .soft_active_need()
                    .unwrap_or(0)
                    .max(self.config.soft_live_need())
                    .max(1);
                merge_hits(
                    &mut nearest,
                    model
                        .knn_from_observer(obs, need, false)
                        .unwrap_or_default(),
                );
            }
            BuildMode::Full => {
                if self.global_ready && self.global > 0.0 && self.global.is_finite() {
                    // Step 1: hard/soft ball seed — everyone within global.
                    merge_hits(
                        &mut nearest,
                        model
                            .neighbors_annulus_from_observer(obs, None, self.global)
                            .unwrap_or_default(),
                    );
                } else {
                    let need = self
                        .config
                        .soft_active_need()
                        .unwrap_or(0)
                        .max(self.config.soft_live_need())
                        .max(1);
                    merge_hits(
                        &mut nearest,
                        model
                            .knn_from_observer(obs, need, false)
                            .unwrap_or_default(),
                    );
                }
                self.extend_soft_ranks(model, obs, &mut nearest);
            }
        }

        nearest
    }

    /// Soft 1 then soft 2: pull missing actives / lives with `d > max(nearest)`.
    fn extend_soft_ranks(
        &self,
        model: &SdoStreamModel,
        obs: ObserverIndex,
        nearest: &mut Vec<NearestNeighbor>,
    ) {
        let min_r = nearest.last().map(|e| e.dist);

        if let Some(need_active) = self.config.soft_active_need() {
            let have = count_live_actives(nearest, model);
            let others = model
                .observer_indices()
                .into_iter()
                .filter(|&o| o != obs && model.is_active_or_false(o))
                .count();
            let want = need_active.min(others);
            if have < want {
                let more = want - have;
                merge_hits(
                    nearest,
                    model
                        .knn_until_active_from_observer_min(obs, more, false, true, min_r, None)
                        .unwrap_or_default(),
                );
            }
        }

        let min_r = nearest.last().map(|e| e.dist);
        let need_live = self.config.soft_live_need();
        let have = count_live(nearest);
        let others = model.observer_indices().len().saturating_sub(1);
        let want = need_live.min(others);
        if have < want {
            let more = want - have;
            merge_hits(
                nearest,
                model
                    .knn_live_from_observer_min(obs, more, false, min_r, None)
                    .unwrap_or_default(),
            );
        }
    }

    fn repair_invalid(&mut self, model: &SdoStreamModel, mode: RepairMode) {
        let global = self.global_ready.then_some(self.global);
        let observers: Vec<_> = self.per_obs.keys().copied().collect();
        for obs in observers {
            if !model.has_observer(obs) {
                continue;
            }
            let valid = self
                .per_obs
                .get(&obs)
                .map(|e| hard_ok_for(obs, e, model, &self.config, global))
                .unwrap_or(false);
            if valid {
                continue;
            }
            match mode {
                RepairMode::AfterFit | RepairMode::LazyGlobal => {
                    // Repair: grow soft ball from current max, then soft ranks.
                    self.repair_one(model, obs);
                }
                RepairMode::AfterSampling => {
                    // After purge, full rebuild is safest if hard broke.
                    self.insert_built(model, obs, BuildMode::Full);
                }
            }
        }
    }

    /// Fit-style repair: annulus to soft cover radius, then soft 1/2.
    fn repair_one(&mut self, model: &SdoStreamModel, obs: ObserverIndex) {
        let global = if self.global_ready {
            Some(self.global)
        } else {
            None
        };
        let cover = global.map(|g| self.config.soft_cover_radius(g));

        let mut nearest = self
            .per_obs
            .get(&obs)
            .map(|e| e.nearest.clone())
            .unwrap_or_default();
        // Drop for_removal / dead during repair.
        nearest.retain(|e| model.has_observer(e.obs) && !e.for_removal);

        if let Some(cover_r) = cover {
            let min_r = nearest.last().map(|e| e.dist);
            // Step 1 (repair): everyone with max < d ≤ global·(1+ε).
            merge_hits(
                &mut nearest,
                model
                    .neighbors_annulus_from_observer(obs, min_r, cover_r)
                    .unwrap_or_default(),
            );
        }
        self.extend_soft_ranks(model, obs, &mut nearest);

        let mut entry = ObserverCutoff {
            nearest,
            density_cutoff: 0.0,
            graph_cutoff: 0.0,
        };
        recompute_cutoffs_for(&mut entry, |o| model.is_active_or_false(o), &self.config);
        self.per_obs.insert(obs, entry);
    }
}

#[derive(Clone, Copy)]
enum BuildMode {
    /// kNN seed only (bootstrap before first global).
    SeedOnly,
    /// Ball (if global) + soft ranks.
    Full,
}

#[derive(Clone, Copy)]
enum RepairMode {
    AfterSampling,
    AfterFit,
    LazyGlobal,
}

/// Hard validity for one observer's nearest list (conditions 1–3).
fn hard_ok_for(
    obs: ObserverIndex,
    entry: &ObserverCutoff,
    model: &SdoStreamModel,
    config: &CutoffConfig,
    global: Option<f64>,
) -> bool {
    let live_n = count_live(&entry.nearest);
    let others_live = model
        .observer_indices()
        .into_iter()
        .filter(|&o| o != obs)
        .count();
    if live_n < config.hard_live_need().min(others_live) {
        return false;
    }

    if let Some(chi) = config.hard_active_need() {
        let act_n = count_live_actives(&entry.nearest, model);
        let others_act = model
            .observer_indices()
            .into_iter()
            .filter(|&o| o != obs && model.is_active_or_false(o))
            .count();
        if act_n < chi.min(others_act) {
            return false;
        }
    }

    if let Some(g) = global {
        let hard_r = config.hard_cover_radius(g);
        if hard_r > 0.0 && hard_r.is_finite() {
            let listed: HashSet<_> = entry
                .nearest
                .iter()
                .filter(|e| !e.for_removal)
                .map(|e| e.obs)
                .collect();
            if let Some(hits) = model.neighbors_annulus_from_observer(obs, None, hard_r) {
                for (o, _) in hits {
                    if o != obs && !listed.contains(&o) {
                        return false;
                    }
                }
            }
        }
    }

    true
}

fn count_live(nearest: &[NearestNeighbor]) -> usize {
    nearest.iter().filter(|e| !e.for_removal).count()
}

fn count_live_actives(nearest: &[NearestNeighbor], model: &SdoStreamModel) -> usize {
    nearest
        .iter()
        .filter(|e| !e.for_removal && model.is_active_or_false(e.obs))
        .count()
}

fn recompute_cutoffs_for(
    entry: &mut ObserverCutoff,
    is_active: impl Fn(ObserverIndex) -> bool,
    config: &CutoffConfig,
) {
    entry.density_cutoff = density_from_nearest(&entry.nearest, config.x);
    entry.graph_cutoff = match config.chi {
        Some(chi) => active_rank_from_nearest(&entry.nearest, chi, &is_active),
        None => 0.0,
    };
}

fn density_from_nearest(nearest: &[NearestNeighbor], x: usize) -> f64 {
    if x == 0 {
        return 0.0;
    }
    let mut seen = 0usize;
    for e in nearest {
        if e.for_removal {
            continue;
        }
        seen += 1;
        if seen >= x {
            return if e.dist.is_finite() && e.dist > 0.0 {
                e.dist
            } else {
                0.0
            };
        }
    }
    // Fewer than x lives: last live distance (or 0).
    nearest
        .iter()
        .rev()
        .find(|e| !e.for_removal)
        .map(|e| e.dist)
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(0.0)
}

fn active_rank_from_nearest(
    nearest: &[NearestNeighbor],
    chi: usize,
    is_active: &impl Fn(ObserverIndex) -> bool,
) -> f64 {
    let mut seen = 0usize;
    let mut last = 0.0;
    for e in nearest {
        if e.for_removal || !is_active(e.obs) {
            continue;
        }
        seen += 1;
        last = e.dist;
        if seen >= chi {
            return e.dist;
        }
    }
    if seen == 0 {
        0.0
    } else {
        last
    }
}

pub(crate) fn nearest_cmp(a: &NearestNeighbor, b: &NearestNeighbor) -> std::cmp::Ordering {
    a.dist
        .partial_cmp(&b.dist)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| a.obs.cmp(&b.obs))
}

fn merge_hits(nearest: &mut Vec<NearestNeighbor>, hits: Vec<(ObserverIndex, f64)>) {
    let mut added = false;
    for (obs, dist) in hits {
        if nearest.iter().any(|e| e.obs == obs) {
            continue;
        }
        nearest.push(NearestNeighbor {
            obs,
            dist,
            for_removal: false,
        });
        added = true;
    }
    if added {
        nearest.sort_by(nearest_cmp);
    }
}

pub(crate) fn median_f64(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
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
        cache.ensure_initialized(&model);
        let at0 = model
            .observer_indices()
            .into_iter()
            .find(|&o| model.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        // Neighbors near 1 and 2 → x=2 → density ~2 (plus tiny mtree ε).
        let d = cache.density_cutoff(at0).unwrap();
        assert!((d - 2.0).abs() < 1e-6, "density={d}");
    }

    #[test]
    fn soft_active_need_at_least_plus_one() {
        let cfg = CutoffConfig {
            x: 3,
            x_safeguard: 0,
            chi: Some(3),
            chi_safeguard: 0,
            radius_safeguard: 0.2,
        };
        // Soft ranks always keep at least +1 beyond hard (safeguard.max(1)).
        assert_eq!(cfg.soft_active_need(), Some(4));
        assert_eq!(cfg.soft_live_need(), 4);
        assert_eq!(cfg.hard_active_need(), Some(3));
        assert_eq!(cfg.hard_live_need(), 3);
    }
}
