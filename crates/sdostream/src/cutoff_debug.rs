//! Brute-force oracle and breakpoint hooks for [`CutoffCache`] nearest/cutoff repair.
//!
//! Enabled only with `--features cutoff_debug`. Hooks are `#[inline(never)]` so LLDB
//! breakpoints on the symbol names are reliable.
//!
//! Hard mismatch (panic): expected hard rank-prefix **observer indices** missing from the
//! cached nearest list. Float cutoff/cover differences are diagnostic only (mtree ε).

use std::collections::HashSet;

use sdo::ObserverIndex;

use crate::cutoff::{NearestNeighbor, CutoffCache, CutoffConfig, ObserverCutoff};
use crate::model::SdoStreamModel;

/// Snapshot of one observer after repair / recompute (breakpoint locals).
#[derive(Debug, Clone)]
pub struct CutoffDebugObserverView<'a> {
    pub obs: ObserverIndex,
    pub x: usize,
    pub chi: Option<usize>,
    pub density_cutoff: f64,
    pub expected_density: f64,
    pub graph_cutoff: f64,
    pub expected_graph: f64,
    pub nearest: &'a [NearestNeighbor],
    pub missing_live_prefix: bool,
    pub missing_active_prefix: bool,
    pub missing_cover: bool,
    pub cover_r: Option<f64>,
    pub global: Option<f64>,
}

/// Soft/hard repair decision for one observer (breakpoint locals).
#[derive(Debug, Clone, Copy)]
pub struct CutoffDebugRepairDecision {
    pub obs: ObserverIndex,
    pub last: Option<f64>,
    pub live_ok: usize,
    pub active_ok: usize,
    pub soft_live: usize,
    pub soft_active: Option<usize>,
    pub hard_ok: bool,
    pub cover_r: f64,
    pub skipped: bool,
}

/// Reasons a cached nearest/cutoff disagrees with the brute-force oracle.
#[derive(Debug, Clone, PartialEq)]
pub struct CutoffMismatch {
    pub obs: ObserverIndex,
    pub density_cutoff: f64,
    pub expected_density: f64,
    pub missing_live_prefix: bool,
    pub missing_active_prefix: bool,
    pub missing_cover: bool,
}

impl std::fmt::Display for CutoffMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "obs={} density={} expected_density={} missing_live={} missing_active={} missing_cover={}",
            self.obs,
            self.density_cutoff,
            self.expected_density,
            self.missing_live_prefix,
            self.missing_active_prefix,
            self.missing_cover
        )
    }
}

/// All other live observers, **mtree metric** distance-sorted.
pub fn oracle_nearest_all_live(
    model: &SdoStreamModel,
    obs: ObserverIndex,
) -> Vec<(ObserverIndex, f64)> {
    let mut nearest: Vec<(ObserverIndex, f64)> = model
        .observer_indices()
        .into_iter()
        .filter(|&other| other != obs)
        .filter_map(|other| Some((other, model.distance_between(obs, other)?)))
        .collect();
    nearest.sort_by(|a, b| {
        a.1.partial_cmp(&b.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    nearest
}

fn density_from_pairs(nearest: &[(ObserverIndex, f64)], x: usize) -> f64 {
    if nearest.is_empty() || x == 0 {
        return 0.0;
    }
    let idx = x.saturating_sub(1).min(nearest.len() - 1);
    nearest[idx].1
}

fn graph_from_pairs(
    nearest: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    chi: usize,
) -> f64 {
    let mut seen = 0usize;
    let mut last = 0.0;
    for &(o, d) in nearest {
        if !model.is_active_or_false(o) {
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

fn missing_prefix_ids(
    cached: &[NearestNeighbor],
    expected: &[(ObserverIndex, f64)],
    n: usize,
) -> bool {
    if n == 0 || expected.is_empty() {
        return false;
    }
    let listed: HashSet<_> = cached
        .iter()
        .filter(|e| !e.for_removal)
        .map(|e| e.obs)
        .collect();
    expected.iter().take(n).any(|(o, _)| !listed.contains(o))
}

fn missing_active_prefix(
    cached: &[NearestNeighbor],
    expected: &[(ObserverIndex, f64)],
    model: &SdoStreamModel,
    chi: usize,
) -> bool {
    if chi == 0 {
        return false;
    }
    let listed: HashSet<_> = cached
        .iter()
        .filter(|e| !e.for_removal)
        .map(|e| e.obs)
        .collect();
    let mut seen = 0usize;
    for &(o, _) in expected {
        if !model.is_active_or_false(o) {
            continue;
        }
        if !listed.contains(&o) {
            return true;
        }
        seen += 1;
        if seen >= chi {
            break;
        }
    }
    false
}

fn missing_cover_ball(
    cached: &[NearestNeighbor],
    expected: &[(ObserverIndex, f64)],
    cover_r: f64,
) -> bool {
    let listed: HashSet<_> = cached
        .iter()
        .filter(|e| !e.for_removal)
        .map(|e| e.obs)
        .collect();
    expected
        .iter()
        .any(|&(o, d)| d <= cover_r && !listed.contains(&o))
}

#[inline(never)]
pub fn cutoff_debug_on_observer(view: &CutoffDebugObserverView<'_>) {
    let _ = view;
}

#[inline(never)]
pub fn cutoff_debug_on_mismatch(m: &CutoffMismatch) {
    let _ = m;
}

#[inline(never)]
pub fn cutoff_debug_on_repair_decision(d: &CutoffDebugRepairDecision) {
    let _ = d;
}

/// Validate one cached entry against the metric oracle (hard rank/cover indices only).
pub fn check_observer(
    obs: ObserverIndex,
    cached: &ObserverCutoff,
    model: &SdoStreamModel,
    config: &CutoffConfig,
    global: Option<f64>,
) -> Option<CutoffMismatch> {
    let expected = oracle_nearest_all_live(model, obs);
    let expected_density = density_from_pairs(&expected, config.x);
    let expected_graph = config
        .chi
        .map(|chi| graph_from_pairs(&expected, model, chi))
        .unwrap_or(0.0);

    let missing_live = missing_prefix_ids(&cached.nearest, &expected, config.x);
    let missing_active = config
        .chi
        .map(|chi| missing_active_prefix(&cached.nearest, &expected, model, chi))
        .unwrap_or(false);
    let cover_r = global.map(|g| config.soft_cover_radius(g));
    let missing_cover = cover_r
        .map(|r| missing_cover_ball(&cached.nearest, &expected, g_hard(global.unwrap_or(0.0))))
        .unwrap_or(false);
    // Hard 3 uses global (not soft cover); soft cover is diagnostic only above.
    let missing_cover_hard = global
        .filter(|g| *g > 0.0 && g.is_finite())
        .map(|g| missing_cover_ball(&cached.nearest, &expected, g))
        .unwrap_or(false);
    let _ = (cover_r, missing_cover);

    let view = CutoffDebugObserverView {
        obs,
        x: config.x,
        chi: config.chi,
        density_cutoff: cached.density_cutoff,
        expected_density,
        graph_cutoff: cached.graph_cutoff,
        expected_graph,
        nearest: &cached.nearest,
        missing_live_prefix: missing_live,
        missing_active_prefix: missing_active,
        missing_cover: missing_cover_hard,
        cover_r,
        global,
    };
    cutoff_debug_on_observer(&view);

    if missing_live || missing_active || missing_cover_hard {
        let m = CutoffMismatch {
            obs,
            density_cutoff: cached.density_cutoff,
            expected_density,
            missing_live_prefix: missing_live,
            missing_active_prefix: missing_active,
            missing_cover: missing_cover_hard,
        };
        cutoff_debug_on_mismatch(&m);
        Some(m)
    } else {
        None
    }
}

fn g_hard(g: f64) -> f64 {
    g
}

/// Validate the whole cache; panics on hard index mismatches.
pub fn validate_cache(cache: &CutoffCache, model: &SdoStreamModel, global: Option<f64>) {
    let config = cache.config().clone();
    for (&obs, entry) in cache.per_obs() {
        if let Some(m) = check_observer(obs, entry, model, &config, global) {
            panic!("cutoff_debug mismatch: {m}");
        }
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
    fn oracle_uses_metric_distance() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(3, 2, 0.0, 0, 10.0, 1).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let model = crate::model::SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        let at0 = model
            .observer_indices()
            .into_iter()
            .find(|&o| model.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        let nn = oracle_nearest_all_live(&model, at0);
        assert_eq!(nn.len(), 2);
        // Metric distances are positive and ordered.
        assert!(nn[0].1 <= nn[1].1);
        assert!(nn[0].1 > 0.0);
    }

    #[test]
    fn validate_initialized_cache() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamConfig::new(4, 2, 0.0, 0, 10.0, 1)
            .with_initial(initial)
            .with_importance_weighted(true);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut model = crate::model::SdoStreamModel::from_initial(&config, &mut rng).unwrap();
        model.refresh_density();
        let cache = model.density_cache().expect("cache");
        validate_cache(cache, &model, Some(cache.global()));
    }
}
