//! Per-observer nearest lists and rank cutoffs (`CutoffCache`).
//!
//! Two scopes share the same repair/coverage machinery:
//! - [`CutoffScope::AllLive`]: cutoff = distance to the `rank`-th other live observer (density).
//! - [`CutoffScope::ActiveOnly`]: cutoff = distance to the `rank`-th active neighbor (graph).

use std::collections::{HashMap, HashSet};

use mtree::distance::EuclideanDistance;
use sdo::ObserverIndex;

use crate::model::SdoStreamModel;

/// Fraction of `radius_safeguard` used as the coverage-growth trigger.
const COVERAGE_TRIGGER_FRAC: f64 = 0.25;

/// Which observers count toward the rank cutoff and seed/repair targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutoffScope {
    /// All live observers (active + idle); used for model density / complementarity.
    AllLive,
    /// Only SDO-active observers; used for clustering graph cutoffs.
    ActiveOnly,
}

/// Parameters for a [`CutoffCache`] instance.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoffConfig {
    pub scope: CutoffScope,
    /// Neighbor rank for the cutoff (x or χ).
    pub rank: usize,
    /// Extra neighbors kept beyond `rank` for seed/repair.
    pub rank_safeguard: usize,
    /// Extra radius factor `ε ≥ 0`: lists cover `global · (1 + ε)`.
    pub radius_safeguard: f64,
}

impl CutoffConfig {
    pub fn density(rank: usize) -> Self {
        Self {
            scope: CutoffScope::AllLive,
            rank,
            rank_safeguard: 0,
            radius_safeguard: 0.2,
        }
    }

    pub fn graph(rank: usize, rank_safeguard: usize, radius_safeguard: f64) -> Self {
        Self {
            scope: CutoffScope::ActiveOnly,
            rank,
            rank_safeguard,
            radius_safeguard,
        }
    }
}

/// Per-observer cutoff and distance-sorted neighbor list.
#[derive(Debug, Clone)]
pub struct ObserverCutoff {
    /// Rank-th neighbor distance under the cache [`CutoffScope`].
    pub cutoff: f64,
    /// Distance-ascending neighbors (not truncated to rank).
    pub nearest: Vec<(ObserverIndex, f64)>,
}

/// Per-observer nearest lists, rank cutoffs, and lagged global median for coverage.
#[derive(Debug, Clone)]
pub struct CutoffCache {
    config: CutoffConfig,
    per_obs: HashMap<ObserverIndex, ObserverCutoff>,
    /// Lagged median of cutoffs; used for the next coverage fill.
    global: f64,
    global_ready: bool,
    seen_epoch: u64,
    live: HashSet<ObserverIndex>,
    actives: HashSet<ObserverIndex>,
}

impl CutoffCache {
    pub fn new(config: CutoffConfig) -> Self {
        Self {
            config,
            per_obs: HashMap::new(),
            global: 0.0,
            global_ready: false,
            seen_epoch: 0,
            live: HashSet::new(),
            actives: HashSet::new(),
        }
    }

    /// Empty placeholder for `mem::replace` during refresh (config preserved by caller).
    pub fn vacant(config: CutoffConfig) -> Self {
        Self::new(config)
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

    pub fn cutoff(&self, obs: ObserverIndex) -> Option<f64> {
        let d = self.per_obs.get(&obs)?.cutoff;
        if d.is_finite() && d > 0.0 {
            Some(d)
        } else {
            None
        }
    }

    pub fn nearest(&self, obs: ObserverIndex) -> Option<&[(ObserverIndex, f64)]> {
        Some(&self.per_obs.get(&obs)?.nearest)
    }

    pub fn nearest_prefix(&self, obs: ObserverIndex, n: usize) -> Option<&[(ObserverIndex, f64)]> {
        let nearest = &self.per_obs.get(&obs)?.nearest;
        if nearest.is_empty() || n == 0 {
            return None;
        }
        Some(&nearest[..n.min(nearest.len())])
    }

    pub fn actives(&self) -> &HashSet<ObserverIndex> {
        &self.actives
    }

    pub fn per_obs(&self) -> &HashMap<ObserverIndex, ObserverCutoff> {
        &self.per_obs
    }

    /// Repair lists and recompute cutoffs / lagged global.
    ///
    /// For [`CutoffScope::ActiveOnly`], call [`SdoStreamModel::fit`] with `now` first
    /// (or pass `now` here). For [`CutoffScope::AllLive`], `now` is ignored.
    pub fn refresh(&mut self, model: &mut SdoStreamModel, now: f64) {
        if self.config.scope == CutoffScope::ActiveOnly {
            model.fit(now);
        }

        let global = if self.global_ready {
            Some(self.global)
        } else {
            self.repair_and_ensure_nearest(model, None);
            Some(self.median_cutoff())
        };
        self.repair_and_ensure_nearest(model, global);
        self.global = self.median_cutoff();
        self.global_ready = true;
        self.seen_epoch = model.active_epoch();
    }

    /// Like [`Self::refresh`], but keeps an existing lagged global when already ready
    /// (does not overwrite `global` with the new median — caller may apply DFS trigger policy).
    pub fn refresh_lists(&mut self, model: &mut SdoStreamModel, now: f64) -> f64 {
        if self.config.scope == CutoffScope::ActiveOnly {
            model.fit(now);
        }

        let global_alt = self.global;
        if !self.global_ready {
            self.repair_and_ensure_nearest(model, None);
            let seed = self.median_cutoff();
            self.repair_and_ensure_nearest(model, Some(seed));
            self.seen_epoch = model.active_epoch();
            return seed;
        }
        self.repair_and_ensure_nearest(model, Some(global_alt));
        self.seen_epoch = model.active_epoch();
        global_alt
    }

    pub fn commit_global(&mut self, global_new: f64) {
        self.global = global_new;
        self.global_ready = true;
    }

    pub fn median_cutoff(&self) -> f64 {
        let mut values: Vec<f64> = match self.config.scope {
            CutoffScope::AllLive => self
                .live
                .iter()
                .filter_map(|o| self.per_obs.get(o).map(|c| c.cutoff))
                .collect(),
            CutoffScope::ActiveOnly => self
                .actives
                .iter()
                .filter_map(|o| self.per_obs.get(o).map(|c| c.cutoff))
                .collect(),
        };
        median_f64(&mut values)
    }

    pub fn seen_epoch(&self) -> u64 {
        self.seen_epoch
    }

    pub fn set_seen_epoch(&mut self, epoch: u64) {
        self.seen_epoch = epoch;
    }

    fn repair_and_ensure_nearest(&mut self, model: &SdoStreamModel, global: Option<f64>) {
        let rank = self.config.rank;
        let rank_safeguard = self.config.rank_safeguard;
        let radius_safeguard = self.config.radius_safeguard;
        let scope = self.config.scope;

        let live_now: HashSet<ObserverIndex> = model.observer_indices().into_iter().collect();
        let actives_now: HashSet<ObserverIndex> = match scope {
            CutoffScope::AllLive => live_now.clone(),
            CutoffScope::ActiveOnly => live_now
                .iter()
                .copied()
                .filter(|&obs| model.is_active(obs))
                .collect(),
        };

        let to_insert: Vec<ObserverIndex> = live_now
            .iter()
            .copied()
            .filter(|obs| {
                !self.live.contains(obs)
                    || (scope == CutoffScope::ActiveOnly
                        && actives_now.contains(obs)
                        && !self.actives.contains(obs))
            })
            .collect();

        let existing: Vec<ObserverIndex> = self
            .per_obs
            .keys()
            .copied()
            .filter(|obs| live_now.contains(obs))
            .collect();
        for obs in existing {
            let cutoff = self.per_obs.get_mut(&obs).expect("existing cutoff");
            insert_candidates(&mut cutoff.nearest, model, obs, &to_insert);
        }

        self.per_obs.retain(|obs, _| live_now.contains(obs));
        for cutoff in self.per_obs.values_mut() {
            cutoff.nearest.retain(|(obs, _)| live_now.contains(obs));
        }

        let seed_rank = rank.saturating_add(rank_safeguard);
        for &obs in &live_now {
            if self.per_obs.contains_key(&obs) {
                continue;
            }
            let mut nearest = if global.is_some() {
                Vec::new()
            } else {
                seed_nearest(model, obs, seed_rank, scope)
            };
            insert_candidates(&mut nearest, model, obs, &to_insert);
            self.per_obs.insert(
                obs,
                ObserverCutoff {
                    cutoff: 0.0,
                    nearest,
                },
            );
        }

        self.live = live_now;
        self.actives = actives_now;

        if let Some(global) = global {
            let need = rank.saturating_add(rank_safeguard);
            let trigger_r = global * (1.0 + COVERAGE_TRIGGER_FRAC * radius_safeguard);
            let cover_r = global * (1.0 + radius_safeguard);
            let live = self.live.clone();
            let observers: Vec<ObserverIndex> = self.per_obs.keys().copied().collect();
            for obs in observers {
                let others_target = match scope {
                    CutoffScope::AllLive => self.live.len() - usize::from(self.live.contains(&obs)),
                    CutoffScope::ActiveOnly => {
                        self.actives.len() - usize::from(self.actives.contains(&obs))
                    }
                };
                let Some(cutoff) = self.per_obs.get_mut(&obs) else {
                    continue;
                };
                let last = cutoff.nearest.last().map(|&(_, d)| d);
                let n_ok = count_for_scope(&cutoff.nearest, model, scope);
                let enough = n_ok >= need.min(others_target);
                let listed: HashSet<ObserverIndex> =
                    cutoff.nearest.iter().map(|&(o, _)| o).collect();
                let missing_live = live.iter().any(|o| *o != obs && !listed.contains(o));
                let need_ball = last.map(|d| d < trigger_r).unwrap_or(true) && missing_live;

                if !need_ball && enough {
                    continue;
                }
                if need_ball {
                    fill_nearest_ball(&mut cutoff.nearest, model, obs, last, cover_r);
                }
                let n_ok = count_for_scope(&cutoff.nearest, model, scope);
                if n_ok < need.min(others_target) {
                    repair_nearest_rank(&mut cutoff.nearest, model, obs, need, scope);
                }
            }
        }

        recompute_cutoffs(&mut self.per_obs, model, rank, scope);
    }

    /// Truncate a nearest list (tests / repair experiments).
    pub fn shrink_nearest(&mut self, obs: ObserverIndex, keep: usize) {
        if let Some(cutoff) = self.per_obs.get_mut(&obs) {
            cutoff.nearest.truncate(keep);
        }
    }
}

fn count_for_scope(
    nearest: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    scope: CutoffScope,
) -> usize {
    match scope {
        CutoffScope::AllLive => nearest.len(),
        CutoffScope::ActiveOnly => nearest
            .iter()
            .filter(|&&(obs, _)| model.is_active(obs))
            .count(),
    }
}

fn seed_nearest(
    model: &SdoStreamModel,
    obs: ObserverIndex,
    rank: usize,
    scope: CutoffScope,
) -> Vec<(ObserverIndex, f64)> {
    match scope {
        CutoffScope::AllLive => model
            .knn_from_observer(obs, rank, false)
            .unwrap_or_default(),
        CutoffScope::ActiveOnly => model
            .knn_until_active_from_observer(obs, rank, false, true)
            .unwrap_or_default(),
    }
}

fn repair_nearest_rank(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    obs: ObserverIndex,
    need: usize,
    scope: CutoffScope,
) {
    let n = count_for_scope(nearest, model, scope);
    if n >= need {
        return;
    }
    let more = need - n;
    let min_radius = nearest.last().map(|&(_, d)| d);
    let hits = match scope {
        CutoffScope::AllLive => model
            .knn_live_from_observer_min(obs, more, false, min_radius, None)
            .unwrap_or_default(),
        CutoffScope::ActiveOnly => model
            .knn_until_active_from_observer_min(obs, more, false, true, min_radius, None)
            .unwrap_or_default(),
    };
    merge_hits(nearest, hits);
}

fn recompute_cutoffs(
    per_obs: &mut HashMap<ObserverIndex, ObserverCutoff>,
    model: &SdoStreamModel,
    rank: usize,
    scope: CutoffScope,
) {
    for cutoff in per_obs.values_mut() {
        cutoff.cutoff = match scope {
            CutoffScope::AllLive => density_from_nearest(&cutoff.nearest, rank),
            CutoffScope::ActiveOnly => active_rank_from_nearest(&cutoff.nearest, model, rank),
        };
    }
}

fn active_rank_from_nearest(
    nearest: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    chi: usize,
) -> f64 {
    let mut seen = 0usize;
    let mut last = 0.0;
    for &(obs, d) in nearest {
        if !model.is_active(obs) {
            continue;
        }
        seen += 1;
        last = d;
        if seen >= chi {
            return d;
        }
    }
    if seen == 0 {
        0.0
    } else {
        last
    }
}

fn density_from_nearest(nearest: &[(ObserverIndex, f64)], x: usize) -> f64 {
    if nearest.is_empty() || x == 0 {
        return 0.0;
    }
    let idx = x.saturating_sub(1).min(nearest.len() - 1);
    let d = nearest[idx].1;
    if d.is_finite() && d > 0.0 {
        d
    } else {
        0.0
    }
}

fn nearest_cmp(a: &(ObserverIndex, f64), b: &(ObserverIndex, f64)) -> std::cmp::Ordering {
    a.1.partial_cmp(&b.1)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| a.0.cmp(&b.0))
}

fn insert_candidates(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    obs: ObserverIndex,
    candidates: &[ObserverIndex],
) {
    let Some(coords) = model.coords(obs) else {
        return;
    };
    let thresh = nearest
        .last()
        .copied()
        .unwrap_or((ObserverIndex::MAX, f64::INFINITY));
    let mut added = false;
    for &cand in candidates {
        if cand == obs || !model.has_observer(cand) {
            continue;
        }
        if nearest.iter().any(|&(o, _)| o == cand) {
            continue;
        }
        let ccoords = model.coords(cand).expect("candidate coords");
        let candidate = (cand, EuclideanDistance::distance_slice(&coords, &ccoords));
        if nearest_cmp(&candidate, &thresh) == std::cmp::Ordering::Less {
            nearest.push(candidate);
            added = true;
        }
    }
    if added {
        nearest.sort_by(nearest_cmp);
    }
}

fn fill_nearest_ball(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    obs: ObserverIndex,
    min_radius: Option<f64>,
    cover_r: f64,
) {
    let hits = model
        .neighbors_annulus_from_observer(obs, min_radius, cover_r)
        .unwrap_or_default();
    merge_hits(nearest, hits);
}

fn merge_hits(nearest: &mut Vec<(ObserverIndex, f64)>, hits: Vec<(ObserverIndex, f64)>) {
    let mut added = false;
    for hit in hits {
        if nearest.iter().any(|&(o, _)| o == hit.0) {
            continue;
        }
        nearest.push(hit);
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
    fn all_live_density_is_xth_distance() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(4, 2, 0.0, 0, 10.0, 1).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        let mut cache = CutoffCache::new(CutoffConfig::density(2));
        cache.refresh(&mut model, 0.0);
        let at0 = model
            .observer_indices()
            .into_iter()
            .find(|&o| model.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        // Neighbors at 1 and 2 → x=2 → density 2.0
        assert!((cache.cutoff(at0).unwrap() - 2.0).abs() < 1e-12);
    }
}
