use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;
use sdostream::SdoStreamModel;

#[derive(Debug, Clone)]
struct ObserverCutoff {
    local: f64,
    /// Other actives, distance-ascending, length ≤ chi.
    nearest: Vec<(ObserverIndex, f64)>,
}

/// Per-observer nearest/local cutoffs, lagged global median, and DFS clusters.
#[derive(Debug, Clone)]
pub(crate) struct CutoffCache {
    per_obs: HashMap<ObserverIndex, ObserverCutoff>,
    /// Lagged global median used by the next DFS (updated at end of each refresh).
    global: f64,
    global_ready: bool,
    seen_epoch: u64,
    cluster_of: HashMap<ObserverIndex, i64>,
    clusters: Vec<Vec<ObserverIndex>>,
}

impl Default for CutoffCache {
    fn default() -> Self {
        Self {
            per_obs: HashMap::new(),
            global: 0.0,
            global_ready: false,
            seen_epoch: 0,
            cluster_of: HashMap::new(),
            clusters: Vec::new(),
        }
    }
}

impl CutoffCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Drop per-observer / cluster state when the active set epoch changes; keep lagged global.
    fn ensure_epoch(&mut self, model: &SdoStreamModel) {
        let epoch = model.active_epoch();
        if epoch != self.seen_epoch {
            self.per_obs.clear();
            self.cluster_of.clear();
            self.clusters.clear();
            self.seen_epoch = epoch;
        }
    }

    fn ensure_refreshed(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        zeta: f64,
        now: f64,
    ) {
        model.fit(now);
        self.ensure_epoch(model);
        if self.per_obs.is_empty() && model.n_active_observers() > 0 {
            self.refresh_clusters(model, chi, zeta, now);
        }
    }

    /// Rebuild nearest/local for all actives, run DFS clusters, then update lagged global.
    pub(crate) fn refresh_clusters(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        zeta: f64,
        now: f64,
    ) {
        model.fit(now);
        let epoch = model.active_epoch();
        self.per_obs.clear();
        self.cluster_of.clear();
        self.clusters.clear();
        self.seen_epoch = epoch;

        let mut actives = model.active_observer_indices();
        actives.sort_unstable();

        for &obs in &actives {
            let (nearest, local) = nearest_and_local(model, obs, chi);
            self.per_obs.insert(obs, ObserverCutoff { local, nearest });
        }

        let mut locals: Vec<f64> = actives
            .iter()
            .map(|&o| self.per_obs[&o].local)
            .collect();
        if !self.global_ready {
            self.global = median_f64(&mut locals);
            self.global_ready = true;
        }
        let global_for_dfs = self.global;

        let mut processed = HashSet::new();
        let mut next_id: i64 = 0;
        for &obs in &actives {
            if processed.contains(&obs) {
                continue;
            }
            let mut component = Vec::new();
            dfs_component(
                &self.per_obs,
                obs,
                zeta,
                global_for_dfs,
                &mut component,
                &mut processed,
            );
            for &member in &component {
                self.cluster_of.insert(member, next_id);
            }
            self.clusters.push(component);
            next_id += 1;
        }

        // Lag for the next refresh.
        self.global = median_f64(&mut locals);
        self.global_ready = true;
    }

    pub(crate) fn local_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        chi: usize,
        zeta: f64,
        now: f64,
    ) -> Option<f64> {
        model.fit(now);
        self.ensure_epoch(model);
        if !model.is_active(obs) {
            return None;
        }
        self.ensure_refreshed(model, chi, zeta, now);
        self.per_obs.get(&obs).map(|o| o.local)
    }

    pub(crate) fn global_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        zeta: f64,
        now: f64,
    ) -> f64 {
        self.ensure_refreshed(model, chi, zeta, now);
        self.global
    }

    pub(crate) fn final_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        chi: usize,
        zeta: f64,
        now: f64,
    ) -> Option<f64> {
        let local = self.local_cutoff(model, obs, chi, zeta, now)?;
        let global = self.global;
        Some(zeta * local + (1.0 - zeta) * global)
    }

    pub(crate) fn clusters(&self) -> &[Vec<ObserverIndex>] {
        &self.clusters
    }

    pub(crate) fn cluster_of(&self, obs: ObserverIndex) -> Option<i64> {
        self.cluster_of.get(&obs).copied()
    }

    /// Global value that will be used on the next DFS (after last refresh).
    #[cfg(test)]
    pub(crate) fn lagged_global(&self) -> (f64, bool) {
        (self.global, self.global_ready)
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
        if !has_edge(distance, node.local, zeta, global) {
            break;
        }
        if processed.contains(&neighbor) {
            continue;
        }
        let Some(other) = per_obs.get(&neighbor) else {
            continue;
        };
        if has_edge(distance, other.local, zeta, global) {
            dfs_component(per_obs, neighbor, zeta, global, component, processed);
        }
    }
}

/// Chi nearest other actives (distance order) and local cutoff from that list.
fn nearest_and_local(
    model: &SdoStreamModel,
    obs: ObserverIndex,
    chi: usize,
) -> (Vec<(ObserverIndex, f64)>, f64) {
    let Some(coords) = model.coords(obs) else {
        return (Vec::new(), 0.0);
    };
    let neighbors = model.knn_active(&coords, chi + 1);
    let nearest: Vec<(ObserverIndex, f64)> = neighbors
        .into_iter()
        .filter(|&(idx, _)| idx != obs)
        .take(chi)
        .collect();
    let local = if nearest.is_empty() {
        0.0
    } else if nearest.len() >= chi {
        nearest[chi - 1].1
    } else {
        nearest.last().expect("nearest non-empty").1
    };
    (nearest, local)
}

fn median_f64(values: &mut [f64]) -> f64 {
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
    use crate::config::SdoStreamClustConfig;
    use rand_chacha::rand_core::SeedableRng;
    use rand_chacha::ChaCha8Rng;
    use sdostream::{InitialCounts, InitialModelSpec, InitialPoints};

    #[test]
    fn median_odd_even() {
        let mut odd = vec![3.0, 1.0, 2.0];
        assert!((median_f64(&mut odd) - 2.0).abs() < 1e-12);
        let mut even = vec![4.0, 1.0, 2.0, 3.0];
        assert!((median_f64(&mut even) - 2.5).abs() < 1e-12);
        let mut empty: Vec<f64> = vec![];
        assert_eq!(median_f64(&mut empty), 0.0);
    }

    fn two_blob_model() -> (SdoStreamModel, CutoffCache, usize, f64) {
        // Two tight groups far apart; zeta=0 → final=global (median of 2nd-NN locals).
        // Intra-blob d≈0.1 < global≈0.2; inter-blob d≈10 does not connect.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 10.0, 10.1, 10.2]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamClustConfig::new(6, 3, 0.0, 0, 10.0, 1, 2, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        (stream, CutoffCache::new(), config.chi, config.zeta)
    }

    #[test]
    fn two_separated_groups_two_components() {
        let (mut stream, mut cache, chi, zeta) = two_blob_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        assert_eq!(cache.clusters().len(), 2);
        let sizes: Vec<usize> = cache.clusters().iter().map(|c| c.len()).collect();
        assert!(sizes.contains(&3) && sizes.iter().filter(|&&s| s == 3).count() == 2);
    }

    #[test]
    fn dense_group_one_component() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        // zeta=0, chi=2 → final = median(locals) ≈ 1.5; unit steps connect as one chain.
        let config = SdoStreamClustConfig::new(4, 2, 0.0, 0, 10.0, 1, 2, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let mut cache = CutoffCache::new();
        cache.refresh_clusters(&mut stream, config.chi, config.zeta, 0.0);
        assert_eq!(cache.clusters().len(), 1);
        assert_eq!(cache.clusters()[0].len(), 4);
    }

    #[test]
    fn one_sided_final_blocks_edge() {
        // zeta=1: final = local. Observer at 0 sees 1 within its final, but 1's local
        // equals d(0,1) so the mutual check fails → 0 stays separate from {1, 1.05}.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 1.05]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![3.0, 2.0, 1.0]),
        };
        let config = SdoStreamClustConfig::new(3, 2, 0.0, 0, 10.0, 1, 2, 1.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let mut cache = CutoffCache::new();
        cache.refresh_clusters(&mut stream, config.chi, config.zeta, 0.0);

        let at0 = stream
            .observer_indices()
            .into_iter()
            .find(|&o| {
                stream
                    .coords(o)
                    .map(|c| c[0].abs() < 1e-9)
                    .unwrap_or(false)
            })
            .expect("observer at 0");
        let at1 = stream
            .observer_indices()
            .into_iter()
            .find(|&o| {
                stream
                    .coords(o)
                    .map(|c| (c[0] - 1.0).abs() < 1e-9)
                    .unwrap_or(false)
            })
            .expect("observer at 1");
        assert_ne!(cache.cluster_of(at0), cache.cluster_of(at1));
        assert_eq!(cache.clusters().len(), 2);
    }

    #[test]
    fn second_refresh_uses_lagged_global() {
        let (mut stream, mut cache, chi, zeta) = two_blob_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        let (g1, ready) = cache.lagged_global();
        assert!(ready);
        assert!(g1 > 0.0);

        // Force rebuild without changing geometry: clear per_obs via fake epoch bump path —
        // call refresh again; lag during DFS equals g1, then global may stay similar.
        let g_before_second = g1;
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        let (g2, _) = cache.lagged_global();
        // Locals unchanged → median unchanged; lag consumed equals previous stored global.
        assert!((g2 - g_before_second).abs() < 1e-12);
    }
}
