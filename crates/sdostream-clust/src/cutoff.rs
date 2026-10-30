//! Cluster graph: ActiveOnly [`CutoffCache`] plus DFS components.
//!
//! Density cutoffs live on [`SdoStreamModel`]; this module only builds the
//! ζ-blended active observer graph used for semantic clustering.

use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;
use sdostream::{CutoffCache, CutoffConfig, CutoffScope, ObserverCutoff, SdoStreamModel};

/// Fraction of `radius_safeguard` used as the DFS-growth trigger on the global median.
const COVERAGE_TRIGGER_FRAC: f64 = 0.25;

/// Graph cutoffs + DFS clusters (no model density).
#[derive(Debug, Clone)]
pub(crate) struct ClusterGraph {
    graph: CutoffCache,
    clusters: Vec<Vec<ObserverIndex>>,
    zeta: f64,
    e: usize,
}

impl ClusterGraph {
    pub(crate) fn new(
        chi: usize,
        rank_safeguard: usize,
        radius_safeguard: f64,
        zeta: f64,
        e: usize,
    ) -> Self {
        Self {
            graph: CutoffCache::new(CutoffConfig::graph(chi, rank_safeguard, radius_safeguard)),
            clusters: Vec::new(),
            zeta,
            e,
        }
    }

    #[cfg(test)]
    pub(crate) fn set_params(
        &mut self,
        chi: usize,
        rank_safeguard: usize,
        radius_safeguard: f64,
        zeta: f64,
        e: usize,
    ) {
        self.graph
            .set_config(CutoffConfig::graph(chi, rank_safeguard, radius_safeguard));
        self.zeta = zeta;
        self.e = e;
    }

    fn ensure_refreshed(&mut self, model: &mut SdoStreamModel, now: f64) {
        model.fit(now);
        if model.active_epoch() == self.graph.seen_epoch() && !self.graph.per_obs().is_empty() {
            return;
        }
        self.refresh_clusters(model, now);
    }

    /// Repair graph nearest lists, refresh cutoffs/global, then run DFS clusters.
    pub(crate) fn refresh_clusters(&mut self, model: &mut SdoStreamModel, now: f64) {
        let mut graph = std::mem::replace(
            &mut self.graph,
            CutoffCache::vacant(CutoffConfig {
                scope: CutoffScope::ActiveOnly,
                rank: 1,
                rank_safeguard: 0,
                radius_safeguard: 0.0,
            }),
        );
        let cfg = graph.config().clone();
        let global_alt = graph.refresh_lists(model, now);
        graph.set_config(cfg);

        self.clusters.clear();

        let mut actives: Vec<ObserverIndex> = graph.actives().iter().copied().collect();
        actives.sort_unstable();

        let global_new = graph.median_cutoff();
        let trigger_r =
            global_alt * (1.0 + COVERAGE_TRIGGER_FRAC * graph.config().radius_safeguard);
        let global_for_dfs = if global_new > trigger_r {
            global_alt
        } else {
            global_new
        };

        let mut processed = HashSet::new();
        for &obs in &actives {
            if processed.contains(&obs) {
                continue;
            }
            let mut component = Vec::new();
            dfs_component(
                graph.per_obs(),
                graph.actives(),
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

        graph.commit_global(global_new);
        self.graph = graph;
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
        self.graph.cutoff(obs)
    }

    pub(crate) fn global_cutoff(&mut self, model: &mut SdoStreamModel, now: f64) -> f64 {
        self.ensure_refreshed(model, now);
        self.graph.global()
    }

    pub(crate) fn final_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        now: f64,
    ) -> Option<f64> {
        let graph = self.graph_cutoff(model, obs, now)?;
        let global = self.graph.global();
        Some(final_of(graph, self.zeta, global))
    }

    /// Stored DFS radius without refreshing the graph (`None` if idle / missing).
    pub(crate) fn stored_final_cutoff(&self, obs: ObserverIndex) -> Option<f64> {
        let local = self.graph.cutoff(obs)?;
        Some(final_of(local, self.zeta, self.graph.global()))
    }

    pub(crate) fn clusters(&self) -> &[Vec<ObserverIndex>] {
        &self.clusters
    }

    #[cfg(test)]
    pub(crate) fn lagged_global(&self) -> (f64, bool) {
        self.graph.lagged_global()
    }

    #[cfg(test)]
    pub(crate) fn nearest_of(&self, obs: ObserverIndex) -> &[(ObserverIndex, f64)] {
        self.graph.nearest(obs).unwrap_or(&[])
    }

    #[cfg(test)]
    pub(crate) fn observer_cutoff(&self, obs: ObserverIndex) -> Option<&ObserverCutoff> {
        self.graph.per_obs().get(&obs)
    }

    #[cfg(test)]
    pub(crate) fn has_observer(&self, obs: ObserverIndex) -> bool {
        self.graph.per_obs().contains_key(&obs)
    }

    #[cfg(test)]
    pub(crate) fn shrink_nearest(&mut self, obs: ObserverIndex, keep: usize) {
        self.graph.shrink_nearest(obs, keep);
    }
}

fn final_of(local: f64, zeta: f64, global: f64) -> f64 {
    zeta * local + (1.0 - zeta) * global
}

fn has_edge(distance: f64, local: f64, zeta: f64, global: f64) -> bool {
    distance < final_of(local, zeta, global)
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
    for &(neighbor, distance) in &node.nearest {
        if !has_edge(distance, node.cutoff, zeta, global) {
            break;
        }
        if !actives.contains(&neighbor) || processed.contains(&neighbor) {
            continue;
        }
        let Some(other) = per_obs.get(&neighbor) else {
            continue;
        };
        if has_edge(distance, other.cutoff, zeta, global) {
            dfs_component(
                per_obs, actives, neighbor, zeta, global, component, processed,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SdoStreamClustConfig;
    use mtree::distance::EuclideanDistance;
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;
    use sdostream::{InitialCounts, InitialModelSpec, InitialPoints};
    use std::collections::HashSet;

    fn two_blob_model() -> (SdoStreamModel, ClusterGraph, usize, f64) {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3, 10.0, 10.1, 10.2, 10.3]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        };
        let config =
            SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let chi = config.effective_chi();
        (
            stream,
            ClusterGraph::new(chi, 0, 0.2, config.zeta, 1),
            chi,
            config.zeta,
        )
    }

    fn at_x(stream: &SdoStreamModel, x: f64) -> ObserverIndex {
        stream
            .observer_indices()
            .into_iter()
            .find(|&o| {
                stream
                    .coords(o)
                    .map(|c| (c[0] - x).abs() < 1e-9)
                    .unwrap_or(false)
            })
            .unwrap_or_else(|| panic!("observer at {x}"))
    }

    fn idle_between_model() -> (SdoStreamModel, ClusterGraph, usize, f64) {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.5, 1.0, 2.0, 3.0, 10.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![10.0, 1.0, 9.0, 8.0, 7.0, 0.5]),
        };
        let config =
            SdoStreamClustConfig::new(6, 3, 0.4, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let chi = config.effective_chi();
        (
            stream,
            ClusterGraph::new(chi, 0, 0.2, config.zeta, 1),
            chi,
            config.zeta,
        )
    }

    fn refresh(graph: &mut ClusterGraph, stream: &mut SdoStreamModel) {
        graph.refresh_clusters(stream, 0.0);
    }

    #[test]
    fn two_separated_groups_two_components() {
        let (mut stream, mut graph, _, _) = two_blob_model();
        refresh(&mut graph, &mut stream);
        assert_eq!(graph.clusters().len(), 2);
        let sizes: Vec<usize> = graph.clusters().iter().map(|c| c.len()).collect();
        assert!(sizes.contains(&4) && sizes.iter().filter(|&&s| s == 4).count() == 2);
    }

    #[test]
    fn min_component_size_e_filters_small_clusters() {
        let (mut stream, mut graph, chi, zeta) = two_blob_model();
        graph.set_params(chi, 0, 0.2, zeta, 5);
        graph.refresh_clusters(&mut stream, 0.0);
        assert!(graph.clusters().is_empty());
        graph.set_params(chi, 0, 0.2, zeta, 4);
        graph.refresh_clusters(&mut stream, 0.0);
        assert_eq!(graph.clusters().len(), 2);
    }

    #[test]
    fn dense_group_one_component() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config =
            SdoStreamClustConfig::new(4, 2, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let mut graph = ClusterGraph::new(config.effective_chi(), 0, 0.2, config.zeta, 1);
        graph.refresh_clusters(&mut stream, 0.0);
        assert_eq!(graph.clusters().len(), 1);
        assert_eq!(graph.clusters()[0].len(), 4);
    }

    #[test]
    fn one_sided_final_blocks_edge() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 1.05]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![3.0, 2.0, 1.0]),
        };
        let config =
            SdoStreamClustConfig::new(3, 2, 0.0, 0, 10.0, 1, 3.0, 1.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let mut graph = ClusterGraph::new(config.effective_chi(), 0, 0.2, config.zeta, 1);
        graph.refresh_clusters(&mut stream, 0.0);

        let at0 = at_x(&stream, 0.0);
        let at1 = at_x(&stream, 1.0);
        assert_ne!(
            graph.clusters().iter().position(|c| c.contains(&at0)),
            graph.clusters().iter().position(|c| c.contains(&at1))
        );
        assert_eq!(graph.clusters().len(), 2);
    }

    #[test]
    fn second_refresh_uses_lagged_global() {
        let (mut stream, mut graph, _, _) = two_blob_model();
        refresh(&mut graph, &mut stream);
        let (g1, ready) = graph.lagged_global();
        assert!(ready);
        assert!(g1 > 0.0);
        refresh(&mut graph, &mut stream);
        let (g2, _) = graph.lagged_global();
        assert!((g2 - g1).abs() < 1e-12);
    }

    #[test]
    fn local_is_chi_th_active_idle_may_sit_in_list() {
        let (mut stream, mut graph, chi, _) = idle_between_model();
        refresh(&mut graph, &mut stream);
        stream.fit(0.0);

        let at0 = at_x(&stream, 0.0);
        let at05 = at_x(&stream, 0.5);
        let at1 = at_x(&stream, 1.0);
        let at2 = at_x(&stream, 2.0);
        assert!(!stream.is_active(at05));
        assert!(stream.is_active(at0) && stream.is_active(at1) && stream.is_active(at2));

        let nearest = graph.nearest_of(at0);
        assert!(
            nearest.iter().any(|&(o, _)| o == at05),
            "close idle should be in nearest: {nearest:?}"
        );
        let g = graph.observer_cutoff(at0).unwrap().cutoff;
        assert!((g - 3.0).abs() < 1e-12, "chi=3 → d(0,3)=3, got {g}");

        stream.refresh_density();
        let density = stream.model_density(at0).unwrap();
        assert!(
            (density - 2.0).abs() < 1e-12,
            "model_density x=3 → d=2, got {density}"
        );
        let _ = chi;
    }

    #[test]
    fn idle_to_active_inserts_and_keeps_old_actives() {
        let (mut stream, mut graph, _, _) = idle_between_model();
        refresh(&mut graph, &mut stream);

        let at0 = at_x(&stream, 0.0);
        let at05 = at_x(&stream, 0.5);
        let at2 = at_x(&stream, 2.0);
        assert!(graph.nearest_of(at0).iter().any(|&(o, _)| o == at2));

        assert!(stream.set_count(at05, 100.0));
        refresh(&mut graph, &mut stream);
        stream.fit(0.0);
        assert!(stream.is_active(at05));

        let nearest = graph.nearest_of(at0);
        assert!(nearest.iter().any(|&(o, _)| o == at05));
        assert!(nearest.iter().any(|&(o, _)| o == at2));
        let g = graph.observer_cutoff(at0).unwrap().cutoff;
        assert!((g - 2.0).abs() < 1e-12, "got {g}");
    }

    #[test]
    fn far_new_observer_not_inserted_close_is() {
        let (mut stream, mut graph, _, _) = idle_between_model();
        refresh(&mut graph, &mut stream);

        let at0 = at_x(&stream, 0.0);
        let far = stream.insert(vec![100.0], 0.0).unwrap().observer_index;
        let close = stream.insert(vec![0.25], 0.0).unwrap().observer_index;
        refresh(&mut graph, &mut stream);

        let nearest = graph.nearest_of(at0);
        assert!(!nearest.iter().any(|&(o, _)| o == far));
        assert!(nearest.iter().any(|&(o, _)| o == close));
    }

    #[test]
    fn clusters_never_contain_idle() {
        let (mut stream, mut graph, _, _) = idle_between_model();
        refresh(&mut graph, &mut stream);
        stream.fit(0.0);
        for component in graph.clusters() {
            for &obs in component {
                assert!(stream.is_active(obs));
            }
        }
        let covered: usize = graph.clusters().iter().map(|c| c.len()).sum();
        assert_eq!(covered, stream.active_observer_indices().len());
    }

    #[test]
    fn insert_before_remove_keeps_candidate_inside_old_last() {
        let (mut stream, mut graph, _, _) = idle_between_model();
        refresh(&mut graph, &mut stream);

        let at0 = at_x(&stream, 0.0);
        let at3 = at_x(&stream, 3.0);
        let last_d = graph.nearest_of(at0).last().expect("nearest").1;
        assert!((last_d - 3.0).abs() < 1e-12);

        let new = stream.replace(at3, vec![1.8], 0.0).unwrap().observer_index;
        refresh(&mut graph, &mut stream);

        let nearest = graph.nearest_of(at0);
        assert!(nearest.iter().any(|&(o, _)| o == new));
        assert!(!nearest.iter().any(|&(o, _)| o == at3));
    }

    #[test]
    fn idle_stays_in_nearest_after_repair() {
        let (mut stream, mut graph, _, _) = idle_between_model();
        refresh(&mut graph, &mut stream);
        let at0 = at_x(&stream, 0.0);
        let at05 = at_x(&stream, 0.5);
        assert!(graph.nearest_of(at0).iter().any(|&(o, _)| o == at05));

        assert!(stream.set_count(at_x(&stream, 2.0), 8.0));
        refresh(&mut graph, &mut stream);
        assert!(graph.nearest_of(at0).iter().any(|&(o, _)| o == at05));
    }

    #[test]
    fn fallback_merges_idle_inside_chi_radius() {
        let (mut stream, mut graph, chi, _) = idle_between_model();
        refresh(&mut graph, &mut stream);

        let at0 = at_x(&stream, 0.0);
        let at1 = at_x(&stream, 1.0);
        let at2 = at_x(&stream, 2.0);
        assert!(stream.set_count(at1, 0.0));
        refresh(&mut graph, &mut stream);
        stream.fit(0.0);
        assert!(!stream.is_active(at1));
        assert!(stream.is_active(at0) && stream.is_active(at2));

        let at05 = at_x(&stream, 0.5);
        assert!(graph.nearest_of(at0).iter().any(|&(o, _)| o == at05));
        let g = graph.observer_cutoff(at0).unwrap().cutoff;
        let fresh = stream.knn_active_from_observer(at0, chi, false).unwrap();
        let expected = if fresh.len() >= chi {
            fresh[chi - 1].1
        } else {
            fresh.last().map(|e| e.1).unwrap_or(0.0)
        };
        assert!((g - expected).abs() < 1e-12, "graph {g} vs {expected}");
    }

    #[test]
    fn per_obs_covers_idle_observers() {
        let (mut stream, mut graph, _, _) = idle_between_model();
        refresh(&mut graph, &mut stream);
        stream.fit(0.0);
        let idle = at_x(&stream, 10.0);
        assert!(!stream.is_active(idle));
        assert!(graph.has_observer(idle));
    }

    #[test]
    fn dfs_connects_pairs_when_chi_reaches_bridge() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.8, 0.9]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config =
            SdoStreamClustConfig::new(4, 3, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let mut graph = ClusterGraph::new(config.effective_chi(), 0, 0.2, config.zeta, 1);
        refresh(&mut graph, &mut stream);
        assert_eq!(graph.clusters().len(), 1);
        assert_eq!(graph.clusters()[0].len(), 4);
    }

    #[test]
    fn nearest_prefix_covers_global_ball_and_chi_actives() {
        let (mut stream, mut graph, chi, _) = idle_between_model();
        refresh(&mut graph, &mut stream);
        stream.fit(0.0);
        let (global, _) = graph.lagged_global();
        for &obs in &stream.observer_indices() {
            let coords = stream.coords(obs).unwrap();
            let nearest = graph.nearest_of(obs);
            let listed: HashSet<_> = nearest.iter().map(|&(o, _)| o).collect();
            for &other in &stream.observer_indices() {
                if other == obs {
                    continue;
                }
                let d = EuclideanDistance::distance_slice(&coords, &stream.coords(other).unwrap());
                if d < global {
                    assert!(listed.contains(&other), "obs {obs} missing {other}");
                }
            }
            let n_active = nearest
                .iter()
                .filter(|&&(o, _)| stream.is_active(o))
                .count();
            let others =
                stream.active_observer_indices().len() - usize::from(stream.is_active(obs));
            assert!(n_active >= chi.min(others));
        }
    }

    #[test]
    fn shrink_below_global_repairs_ball() {
        let (mut stream, mut graph, chi, zeta) = idle_between_model();
        graph.set_params(chi, 0, 0.0, zeta, 1);
        graph.refresh_clusters(&mut stream, 0.0);
        stream.fit(0.0);
        let (global, _) = graph.lagged_global();
        let at0 = at_x(&stream, 0.0);
        graph.shrink_nearest(at0, 1);
        let last = graph.nearest_of(at0).last().expect("kept one").1;
        assert!(last < global);
        graph.refresh_clusters(&mut stream, 0.0);
        let nearest = graph.nearest_of(at0);
        let listed: HashSet<_> = nearest.iter().map(|&(o, _)| o).collect();
        let coords = stream.coords(at0).unwrap();
        for &other in &stream.observer_indices() {
            if other == at0 {
                continue;
            }
            let d = EuclideanDistance::distance_slice(&coords, &stream.coords(other).unwrap());
            if d < global {
                assert!(listed.contains(&other));
            }
        }
    }

    #[test]
    fn insert_after_first_refresh_fills_from_range_ball() {
        let (mut stream, mut graph, _, _) = idle_between_model();
        refresh(&mut graph, &mut stream);
        let (ready_global, ready) = graph.lagged_global();
        assert!(ready && ready_global > 0.0);

        let at0 = at_x(&stream, 0.0);
        let close = stream.insert(vec![0.25], 0.0).unwrap().observer_index;
        refresh(&mut graph, &mut stream);

        assert!(graph.nearest_of(at0).iter().any(|&(o, _)| o == close));
        let listed: HashSet<_> = graph.nearest_of(close).iter().map(|&(o, _)| o).collect();
        assert!(listed.contains(&at0));
        let (global, _) = graph.lagged_global();
        let coords = stream.coords(close).unwrap();
        for &other in &stream.observer_indices() {
            if other == close {
                continue;
            }
            let d = EuclideanDistance::distance_slice(&coords, &stream.coords(other).unwrap());
            if d < global {
                assert!(listed.contains(&other));
            }
        }
    }
}
