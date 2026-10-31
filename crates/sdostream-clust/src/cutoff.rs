//! Cluster graph: DFS components over active observers using the stream's shared nearest lists.
//!
//! Density and graph cutoffs share one [`sdostream::CutoffCache`] on [`SdoStreamModel`].
//! This module only runs ζ-blended DFS and the lagged-global / DFS-trigger policy.
//!
//! Important: DFS may use either the lagged or the new median as coverage radius. Nearest
//! lists are repaired for Hard 3 against that radius **only when DFS adopts a larger new
//! median**; see [`ClusterGraph::refresh_clusters`].

use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;
use sdostream::{ObserverCutoff, SdoStreamModel};

#[cfg(test)]
use sdostream::NearestNeighbor;

/// Fraction of `radius_safeguard` used as the DFS-growth trigger on the global median.
const COVERAGE_TRIGGER_FRAC: f64 = 0.25;

/// Graph clustering state (DFS components). Nearest lists live on the stream model.
#[derive(Debug, Clone)]
pub(crate) struct ClusterGraph {
    clusters: Vec<Vec<ObserverIndex>>,
    zeta: f64,
    e: usize,
    /// Lagged global used for DFS edges (may differ from cache global mid-refresh).
    dfs_global: f64,
    radius_safeguard: f64,
}

impl ClusterGraph {
    pub(crate) fn new(zeta: f64, e: usize, radius_safeguard: f64) -> Self {
        Self {
            clusters: Vec::new(),
            zeta,
            e,
            dfs_global: 0.0,
            radius_safeguard,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_params(&mut self, zeta: f64, e: usize, radius_safeguard: f64) {
        self.zeta = zeta;
        self.e = e;
        self.radius_safeguard = radius_safeguard;
    }

    fn ensure_refreshed(&mut self, model: &mut SdoStreamModel, now: f64) {
        model.fit(now);
        let epoch = model.active_epoch();
        let seen = model.density_cache().map(|c| c.seen_epoch()).unwrap_or(0);
        let empty = model
            .density_cache()
            .map(|c| c.per_obs().is_empty())
            .unwrap_or(true);
        if epoch == seen && !empty {
            return;
        }
        self.refresh_clusters(model, now);
    }

    /// Rebuild active components after a fit.
    ///
    /// Nearest lists live on the stream model; this method only chooses which coverage
    /// radius DFS may trust, walks edges, then lags the new median for the next batch.
    ///
    /// # Why each step
    ///
    /// 1. **`fit`** — Warm active/idle. Graph cutoffs and Hard 1 only make sense with a
    ///    fresh active set.
    ///
    /// 2. **Snapshot `global_alt`** — Lagged median from the last commit. Lists were last
    ///    hard-validated against this radius (Hard 3: everyone with `d ≤ global_alt`).
    ///
    /// 3. **`ensure_cutoffs_after_fit`** — Drop removed observers, recompute density/graph
    ///    cutoffs after active flips, repair Hard 1/2/3 against **`global_alt`**. Does not
    ///    adopt a new median yet so we can still decide the DFS radius safely.
    ///
    /// 4. **`global_new = median(graph cutoffs)`** — Candidate next lagged global.
    ///
    /// 5. **DFS trigger** — If `global_new` jumps above
    ///    `global_alt · (1 + 0.25·ε)`, keep `global_for_dfs = global_alt` so one noisy
    ///    median spike cannot explode components. Otherwise `global_for_dfs = global_new`.
    ///
    /// 6. **Conditional Hard-3 repair for DFS** — Edge checks use
    ///    `ζ·local + (1−ζ)·global_for_dfs`, so nearest lists must cover that radius:
    ///    - DFS uses **`global_new`** and it is **larger** than `global_alt` → Hard 3 is
    ///      stricter → `ensure_cutoffs_for_global(global_new)` before walking.
    ///    - DFS keeps **`global_alt`** → lists already valid for that ball → skip.
    ///    - `global_new ≤ global_alt` → weaker/equal Hard 3 → skip.
    ///
    /// 7. **DFS** — Bidirectional edges on the (now adequate) nearest lists; keep
    ///    components with size ≥ `e`.
    ///
    /// 8. **`commit_global(global_new)`** — Always lag the new median for the next refresh.
    ///    If DFS deferred growth (`global_alt`), Hard 3 for `global_new` is repaired lazily
    ///    on a later `ensure_ready` / refresh — not required for this DFS pass.
    pub(crate) fn refresh_clusters(&mut self, model: &mut SdoStreamModel, now: f64) {
        // (1) Active set for graph ranks / Hard 1.
        model.fit(now);

        // (2) Lagged coverage radius lists were last validated against.
        let global_alt = if model.cutoff_global_ready() {
            model.cutoff_global()
        } else {
            0.0
        };

        // (3) Repair against lagged global; leave median uncommitted.
        model.ensure_cutoffs_after_fit();
        if model.density_cache().is_none() {
            return;
        }

        // (4) New median from (possibly repaired) graph cutoffs.
        let global_new = model.median_cutoff_value();

        // (5) Cap one-step DFS growth when the median spikes.
        let trigger_r = global_alt * (1.0 + COVERAGE_TRIGGER_FRAC * self.radius_safeguard);
        let use_new_for_dfs = !(global_new > trigger_r && global_alt > 0.0);
        let global_for_dfs = if use_new_for_dfs {
            global_new
        } else {
            global_alt
        };
        self.dfs_global = global_for_dfs;

        // (6) Only when DFS adopts a stricter Hard-3 ball than `global_alt`.
        if use_new_for_dfs && global_new > global_alt && global_new > 0.0 && global_new.is_finite()
        {
            model.ensure_cutoffs_for_global(global_new);
        }

        self.clusters.clear();

        let Some(cache) = model.density_cache() else {
            return;
        };

        let mut actives: Vec<ObserverIndex> = model.active_observer_indices();
        actives.sort_unstable();

        // Clone so we can commit global afterward without holding a borrow on the cache.
        let per_obs = cache.per_obs().clone();
        let epoch = model.active_epoch();

        // (7) Walk ζ-blended edges; nearest lists are valid for `global_for_dfs`.
        let mut processed = HashSet::new();
        let actives_set: HashSet<_> = actives.iter().copied().collect();
        for &obs in &actives {
            if processed.contains(&obs) {
                continue;
            }
            let mut component = Vec::new();
            dfs_component(
                &per_obs,
                &actives_set,
                obs,
                self.zeta,
                global_for_dfs,
                &mut component,
                &mut processed,
            );
            if component.len() >= self.e {
                self.clusters.push(component);
            }
        }

        // (8) Lag new median; deferred Hard-3 growth is lazy until next ensure/refresh.
        model.commit_cutoff_global(global_new);
        if let Some(c) = model.cutoff_cache_mut() {
            c.set_seen_epoch(epoch);
        }
    }

    pub(crate) fn graph_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        now: f64,
    ) -> Option<f64> {
        model.fit(now);
        if !model.is_active(obs) {
            return None;
        }
        self.ensure_refreshed(model, now);
        model.model_graph_cutoff(obs)
    }

    pub(crate) fn global_cutoff(&mut self, model: &mut SdoStreamModel, now: f64) -> f64 {
        self.ensure_refreshed(model, now);
        model.cutoff_global()
    }

    pub(crate) fn final_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        now: f64,
    ) -> Option<f64> {
        let graph = self.graph_cutoff(model, obs, now)?;
        let global = model.cutoff_global();
        Some(final_of(graph, self.zeta, global))
    }

    /// Stored DFS radius without refreshing (`None` if idle / missing).
    pub(crate) fn stored_final_cutoff(
        &self,
        model: &SdoStreamModel,
        obs: ObserverIndex,
    ) -> Option<f64> {
        let local = model.model_graph_cutoff(obs)?;
        Some(final_of(local, self.zeta, model.cutoff_global()))
    }

    pub(crate) fn clusters(&self) -> &[Vec<ObserverIndex>] {
        &self.clusters
    }

    #[cfg(test)]
    pub(crate) fn lagged_global(&self, model: &SdoStreamModel) -> (f64, bool) {
        model
            .density_cache()
            .map(|c| c.lagged_global())
            .unwrap_or((0.0, false))
    }

    #[cfg(test)]
    pub(crate) fn nearest_of<'a>(
        &self,
        model: &'a SdoStreamModel,
        obs: ObserverIndex,
    ) -> &'a [NearestNeighbor] {
        model
            .density_cache()
            .and_then(|c| c.nearest(obs))
            .unwrap_or(&[])
    }

    #[cfg(test)]
    pub(crate) fn observer_cutoff<'a>(
        &self,
        model: &'a SdoStreamModel,
        obs: ObserverIndex,
    ) -> Option<&'a ObserverCutoff> {
        model.density_cache()?.per_obs().get(&obs)
    }

    #[cfg(test)]
    pub(crate) fn has_observer(&self, model: &SdoStreamModel, obs: ObserverIndex) -> bool {
        model
            .density_cache()
            .map(|c| c.per_obs().contains_key(&obs))
            .unwrap_or(false)
    }

    #[cfg(test)]
    pub(crate) fn shrink_nearest(
        &self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        keep: usize,
    ) {
        let _ = self;
        model.shrink_cutoff_nearest(obs, keep);
    }
}

fn final_of(local: f64, zeta: f64, global: f64) -> f64 {
    zeta * local + (1.0 - zeta) * global
}

fn has_edge(distance: f64, local: f64, zeta: f64, global: f64) -> bool {
    distance < final_of(local, zeta, global)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SdoStreamClustConfig;
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;
    use sdostream::{InitialCounts, InitialModelSpec, InitialPoints};

    fn two_blob_setup() -> (SdoStreamModel, ClusterGraph) {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3, 10.0, 10.1, 10.2, 10.3]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        };
        let config =
            SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        stream.set_cutoff_config(config.cutoff_config());
        let graph = ClusterGraph::new(config.zeta, 1, config.nearest_radius_safeguard);
        (stream, graph)
    }

    #[test]
    fn two_separated_groups_two_components() {
        let (mut stream, mut graph) = two_blob_setup();
        graph.refresh_clusters(&mut stream, 0.0);
        assert_eq!(graph.clusters().len(), 2);
    }

    #[test]
    fn graph_cutoff_is_chi_th_active() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config =
            SdoStreamClustConfig::new(4, 2, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        stream.set_cutoff_config(config.cutoff_config());
        let mut graph = ClusterGraph::new(config.zeta, 1, 0.2);
        graph.refresh_clusters(&mut stream, 0.0);
        let at0 = stream
            .observer_indices()
            .into_iter()
            .find(|&o| stream.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        let g = stream.model_graph_cutoff(at0).expect("graph");
        // χ=3 → third active neighbor ≈ distance 3 (plus tiny mtree ε).
        assert!((g - 3.0).abs() < 1e-5, "graph_cutoff={g}");
        let density = {
            stream.refresh_density();
            stream.model_density(at0)
        };
        // With IPW off by default density cache may still exist via set_cutoff_config.
        if let Some(d) = density {
            // x=2 → ~2
            assert!((d - 2.0).abs() < 1e-5, "density={d}");
        }
        let _ = graph;
    }

    #[test]
    fn metric_distance_between_observers() {
        let (stream, _) = two_blob_setup();
        let ids: Vec<_> = stream.observer_indices();
        let d = stream.distance_between(ids[0], ids[1]).expect("distance");
        assert!(d > 0.0);
        // Symmetric.
        let d2 = stream.distance_between(ids[1], ids[0]).unwrap();
        assert!((d - d2).abs() < 1e-15);
    }
}

fn dfs_component(
    per_obs: &HashMap<ObserverIndex, ObserverCutoff>,
    actives: &HashSet<ObserverIndex>,
    obs: ObserverIndex,
    zeta: f64,
    global: f64,
    component: &mut Vec<ObserverIndex>,
    processed: &mut HashSet<ObserverIndex>,
) {
    processed.insert(obs);
    component.push(obs);
    let Some(node) = per_obs.get(&obs) else {
        return;
    };
    for neighbor in &node.nearest {
        if neighbor.for_removal {
            continue;
        }
        // Nearest is sorted by distance: once past the local final radius, stop.
        if !has_edge(neighbor.dist, node.graph_cutoff, zeta, global) {
            break;
        }
        if !actives.contains(&neighbor.obs) || processed.contains(&neighbor.obs) {
            continue;
        }
        let Some(other) = per_obs.get(&neighbor.obs) else {
            continue;
        };
        if has_edge(neighbor.dist, other.graph_cutoff, zeta, global) {
            dfs_component(
                per_obs,
                actives,
                neighbor.obs,
                zeta,
                global,
                component,
                processed,
            );
        }
    }
}
