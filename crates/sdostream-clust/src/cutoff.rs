//! Cluster graph: iterative DFS over active observers using ζ-blended graph cutoffs.
//!
//! ```text
//! final(o) = ζ · graph_cutoff(o)
//!          + (1 − ζ) · median({ graph_cutoff(n) | n ∈ χ nearest active neighbors of o })
//! candidate a↔b ⇔ a is in b's reach-list  ∨  b is in a's reach-list
//! edge      a↔b ⇔ candidate ∧ d < final(a) ∧ d < final(b)
//! ```
//!
//! `reach = min(χ + buffer, n_active − 1)`, and the buffer is 0 when `ζ = 1`.
//! Graph cutoffs come from the stream [`CutoffCache`] / M-Tree; there is no lagged global.

use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;
use sdostream::{median_f64, SdoStreamModel};

/// Graph clustering state (DFS components).
#[derive(Debug, Clone)]
pub(crate) struct ClusterGraph {
    clusters: Vec<Vec<ObserverIndex>>,
    zeta: f64,
    e: usize,
    chi: usize,
    /// Active-list length scanned for edge candidates (`χ` when `ζ = 1`).
    reach: usize,
    /// `active_epoch` last used for a successful refresh (`None` = never).
    seen_epoch: Option<u64>,
}

impl ClusterGraph {
    pub(crate) fn new(zeta: f64, e: usize, chi: usize, reach: usize) -> Self {
        Self {
            clusters: Vec::new(),
            zeta,
            e,
            chi,
            reach,
            seen_epoch: None,
        }
    }

    fn ensure_refreshed(&mut self, model: &mut SdoStreamModel, now: f64) {
        model.fit(now);
        let epoch = model.active_epoch();
        if self.seen_epoch == Some(epoch) {
            return;
        }
        self.refresh_clusters(model, now);
    }

    /// Rebuild active components after a fit.
    pub(crate) fn refresh_clusters(&mut self, model: &mut SdoStreamModel, now: f64) {
        model.fit(now);
        model.ensure_active_graph_cutoffs();

        let Some(chi) = model
            .density_cache()
            .and_then(|c| c.config().chi)
            .filter(|&c| c > 0)
        else {
            self.clusters.clear();
            self.seen_epoch = Some(model.active_epoch());
            return;
        };
        self.chi = chi;

        let mut actives: Vec<ObserverIndex> = model.active_observer_indices();
        actives.sort_unstable();
        let actives_set: HashSet<_> = actives.iter().copied().collect();

        // Precompute graph cutoffs and neighbor lists for every active observer once,
        // avoiding repeated M-Tree queries in compute_final and dfs_component.
        let mut graph_cutoffs: HashMap<ObserverIndex, f64> =
            HashMap::with_capacity(actives.len());
        let mut neighbor_lists: HashMap<ObserverIndex, Vec<(ObserverIndex, f64)>> =
            HashMap::with_capacity(actives.len());
        for &obs in &actives {
            if let Some(d) = model.model_graph_cutoff(obs) {
                graph_cutoffs.insert(obs, d);
            }
            if let Some(neighbors) = model.active_graph_neighbors(obs, chi) {
                neighbor_lists.insert(obs, neighbors);
            } else {
                neighbor_lists.insert(obs, Vec::new());
            }
        }

        // Precompute final cutoffs for every active observer from the precomputed data.
        let mut finals: HashMap<ObserverIndex, f64> = HashMap::with_capacity(actives.len());
        for &obs in &actives {
            if let Some(f) = compute_final_cached(
                obs,
                self.zeta,
                &graph_cutoffs,
                &neighbor_lists,
            ) {
                finals.insert(obs, f);
            }
        }

        self.clusters.clear();
        let mut processed = HashSet::new();
        for &obs in &actives {
            if processed.contains(&obs) {
                continue;
            }
            let mut component = Vec::new();
            dfs_component_cached(
                &actives_set,
                &finals,
                &neighbor_lists,
                obs,
                &mut component,
                &mut processed,
            );
            if component.len() >= self.e {
                self.clusters.push(component);
            }
        }

        self.seen_epoch = Some(model.active_epoch());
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
        model.ensure_graph_cutoff(obs)
    }

    pub(crate) fn final_cutoff(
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
        let chi = self.chi.max(
            model
                .density_cache()
                .and_then(|c| c.config().chi)
                .unwrap_or(0),
        );
        if chi == 0 {
            return None;
        }
        compute_final(model, obs, chi, self.zeta)
    }

    /// Stored final cutoff without refreshing (`None` if idle / missing).
    pub(crate) fn stored_final_cutoff(
        &self,
        model: &SdoStreamModel,
        obs: ObserverIndex,
    ) -> Option<f64> {
        if !model.is_active_or_false(obs) {
            return None;
        }
        let chi = self.chi.max(
            model
                .density_cache()
                .and_then(|c| c.config().chi)
                .unwrap_or(0),
        );
        if chi == 0 {
            return None;
        }
        compute_final(model, obs, chi, self.zeta)
    }

    pub(crate) fn clusters(&self) -> &[Vec<ObserverIndex>] {
        &self.clusters
    }
}

fn compute_final(model: &SdoStreamModel, obs: ObserverIndex, chi: usize, zeta: f64) -> Option<f64> {
    let local = model.model_graph_cutoff(obs)?;
    let neighbors = model
        .active_graph_neighbors(obs, chi)
        .or_else(|| model.knn_active_from_observer(obs, chi, false))
        .unwrap_or_default();
    let mut neighbor_cutoffs: Vec<f64> = neighbors
        .iter()
        .filter_map(|&(n, _)| model.model_graph_cutoff(n))
        .collect();
    let neighbor_med = median_f64(&mut neighbor_cutoffs);
    let final_c = final_of(local, zeta, neighbor_med);
    (final_c.is_finite() && final_c > 0.0).then_some(final_c)
}

/// Precomputed variant of [`compute_final`]: reads graph cutoffs and neighbor lists
/// from precomputed maps instead of querying the model/M-Tree per call.
fn compute_final_cached(
    obs: ObserverIndex,
    zeta: f64,
    graph_cutoffs: &HashMap<ObserverIndex, f64>,
    neighbor_lists: &HashMap<ObserverIndex, Vec<(ObserverIndex, f64)>>,
) -> Option<f64> {
    let local = *graph_cutoffs.get(&obs)?;
    let neighbors = neighbor_lists.get(&obs).cloned().unwrap_or_default();
    let mut neighbor_cutoffs: Vec<f64> = neighbors
        .iter()
        .filter_map(|&(n, _)| graph_cutoffs.get(&n).copied())
        .collect();
    let neighbor_med = median_f64(&mut neighbor_cutoffs);
    let final_c = final_of(local, zeta, neighbor_med);
    (final_c.is_finite() && final_c > 0.0).then_some(final_c)
}

fn final_of(local: f64, zeta: f64, neighbor_median: f64) -> f64 {
    zeta * local + (1.0 - zeta) * neighbor_median
}

fn has_edge(distance: f64, final_a: f64, final_b: f64) -> bool {
    distance < final_a && distance < final_b
}

fn dfs_component(
    model: &SdoStreamModel,
    actives: &HashSet<ObserverIndex>,
    finals: &HashMap<ObserverIndex, f64>,
    reach: usize,
    obs: ObserverIndex,
    component: &mut Vec<ObserverIndex>,
    processed: &mut HashSet<ObserverIndex>,
) {
    let mut stack = vec![obs];
    processed.insert(obs);
    while let Some(current) = stack.pop() {
        component.push(current);
        let Some(&final_obs) = finals.get(&current) else {
            continue;
        };
        if !(final_obs.is_finite() && final_obs > 0.0) {
            continue;
        }
        let candidates = model
            .active_graph_neighbors(current, reach)
            .or_else(|| model.knn_active_from_observer(current, reach, false))
            .unwrap_or_default();
        for (neighbor, dist) in candidates {
            if !actives.contains(&neighbor) || processed.contains(&neighbor) {
                continue;
            }
            let Some(&final_n) = finals.get(&neighbor) else {
                continue;
            };
            if has_edge(dist, final_obs, final_n) {
                processed.insert(neighbor);
                stack.push(neighbor);
            }
        }
    }
}

/// Precomputed variant of [`dfs_component`]: reads neighbor lists from a precomputed map
/// instead of querying the model/M-Tree per call.
fn dfs_component_cached(
    actives: &HashSet<ObserverIndex>,
    finals: &HashMap<ObserverIndex, f64>,
    neighbor_lists: &HashMap<ObserverIndex, Vec<(ObserverIndex, f64)>>,
    obs: ObserverIndex,
    component: &mut Vec<ObserverIndex>,
    processed: &mut HashSet<ObserverIndex>,
) {
    let mut stack = vec![obs];
    processed.insert(obs);
    while let Some(current) = stack.pop() {
        component.push(current);
        let Some(&final_obs) = finals.get(&current) else {
            continue;
        };
        if !(final_obs.is_finite() && final_obs > 0.0) {
            continue;
        }
        let candidates = neighbor_lists.get(&current).cloned().unwrap_or_default();
        for (neighbor, dist) in candidates {
            if !actives.contains(&neighbor) || processed.contains(&neighbor) {
                continue;
            }
            let Some(&final_n) = finals.get(&neighbor) else {
                continue;
            };
            if has_edge(dist, final_obs, final_n) {
                processed.insert(neighbor);
                stack.push(neighbor);
            }
        }
    }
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
        let mut config = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0);
        config.stream = config.stream.with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        stream.set_cutoff_config(config.cutoff_config());
        let graph = ClusterGraph::new(
            config.zeta,
            1,
            config.effective_chi(),
            config.effective_reach(),
        );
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
        let mut config = SdoStreamClustConfig::new(4, 2, 0.0, 0, 10.0, 1, 3.0, 0.0);
        config.stream = config.stream.with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        stream.set_cutoff_config(config.cutoff_config());
        let mut graph = ClusterGraph::new(
            config.zeta,
            1,
            config.effective_chi(),
            config.effective_reach(),
        );
        graph.refresh_clusters(&mut stream, 0.0);
        let at0 = stream
            .observer_indices()
            .into_iter()
            .find(|&o| stream.coords(o).map(|c| c[0].abs() < 1e-9).unwrap_or(false))
            .unwrap();
        let g = stream.model_graph_cutoff(at0).expect("graph");
        assert!((g - 3.0).abs() < 1e-5, "graph_cutoff={g}");
        let density = {
            stream.refresh_density();
            stream.model_density(at0)
        };
        if let Some(d) = density {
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
        let d2 = stream.distance_between(ids[1], ids[0]).unwrap();
        assert!((d - d2).abs() < 1e-15);
    }
}
