use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;
use sdostream::SdoStreamModel;

#[derive(Debug, Clone)]
struct ObserverCutoff {
    local: f64,
    /// Distance-ascending neighbors (active and idle); not truncated.
    nearest: Vec<(ObserverIndex, f64)>,
}

/// Per-observer nearest/local cutoffs, lagged global median, and DFS components.
#[derive(Debug, Clone)]
pub(crate) struct CutoffCache {
    per_obs: HashMap<ObserverIndex, ObserverCutoff>,
    /// Lagged global median used by the next DFS (updated at end of each refresh).
    global: f64,
    global_ready: bool,
    seen_epoch: u64,
    clusters: Vec<Vec<ObserverIndex>>,
    live: HashSet<ObserverIndex>,
    actives: HashSet<ObserverIndex>,
}

impl Default for CutoffCache {
    fn default() -> Self {
        Self {
            per_obs: HashMap::new(),
            global: 0.0,
            global_ready: false,
            seen_epoch: 0,
            clusters: Vec::new(),
            live: HashSet::new(),
            actives: HashSet::new(),
        }
    }
}

impl CutoffCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn ensure_refreshed(&mut self, model: &mut SdoStreamModel, chi: usize, zeta: f64, now: f64) {
        model.fit(now);
        if model.active_epoch() == self.seen_epoch && !self.per_obs.is_empty() {
            return;
        }
        self.refresh_clusters(model, chi, zeta, now);
    }

    /// Repair nearest/local, run DFS clusters, then update lagged global.
    pub(crate) fn refresh_clusters(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        zeta: f64,
        now: f64,
    ) {
        // Fit the stream model, then repair nearest lists and local cutoffs.
        model.fit(now);
        self.repair_nearest(model, chi);
        self.seen_epoch = model.active_epoch();
        self.clusters.clear();

        // Stable order so DFS components are deterministic.
        let mut actives: Vec<ObserverIndex> = self.actives.iter().copied().collect();
        actives.sort_unstable();

        // First refresh: seed global from the current local median so DFS has a cutoff.
        let mut locals: Vec<f64> = actives.iter().map(|&o| self.per_obs[&o].local).collect();
        if !self.global_ready {
            self.global = median_f64(&mut locals);
            self.global_ready = true;
        }
        // Later refreshes keep last epoch's global (lagged) for this DFS.
        let global_for_dfs = self.global;

        // Connected components of actives under the zeta-blended cutoff graph.
        let mut processed = HashSet::new();
        for &obs in &actives {
            if processed.contains(&obs) {
                continue;
            }
            let mut component = Vec::new();
            dfs_component(
                &self.per_obs,
                &self.actives,
                obs,
                zeta,
                global_for_dfs,
                &mut component,
                &mut processed,
            );
            self.clusters.push(component);
        }

        // Store this epoch's local median as the lagged global for the next DFS.
        self.global = median_f64(&mut locals);
        self.global_ready = true;
    }

    /// Incremental repair of per-observer nearest lists after observer/active-set changes.
    fn repair_nearest(&mut self, model: &SdoStreamModel, chi: usize) {
        // Current live observers and the subset that is active this epoch.
        let live_now: HashSet<ObserverIndex> = model.observer_indices().into_iter().collect();
        let actives_now: HashSet<ObserverIndex> = live_now
            .iter()
            .copied()
            .filter(|&obs| model.is_active(obs))
            .collect();

        // New observers, plus those that just became active (must enter others' lists).
        let to_insert: Vec<ObserverIndex> = live_now
            .iter()
            .copied()
            .filter(|obs| {
                !self.live.contains(obs)
                    || (actives_now.contains(obs) && !self.actives.contains(obs))
            })
            .collect();

        // Offer those candidates into existing live observers' nearest lists (if closer than last).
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

        // Drop removed observers from the cache and from remaining nearest lists.
        self.per_obs.retain(|obs, _| live_now.contains(obs));
        for cutoff in self.per_obs.values_mut() {
            cutoff.nearest.retain(|(obs, _)| live_now.contains(obs));
        }

        // Seed nearest lists for observers that were not cached yet.
        for &obs in &live_now {
            if self.per_obs.contains_key(&obs) {
                continue;
            }
            let mut nearest = get_nearest_chi_obs(model, obs, chi);
            insert_candidates(&mut nearest, model, obs, &to_insert);
            self.per_obs.insert(
                obs,
                ObserverCutoff {
                    local: 0.0,
                    nearest,
                },
            );
        }

        // If a list still has fewer than chi active neighbors, merge a KNN refill; then recompute local.
        for (&obs, cutoff) in &mut self.per_obs {
            let n = count_actives(&cutoff.nearest, model);
            let others = actives_now.len() - usize::from(actives_now.contains(&obs));
            if n < chi && others > n {
                repair_nearest_chi_obs(&mut cutoff.nearest, model, obs, chi);
            }
            cutoff.local = local_from_nearest(&cutoff.nearest, model, chi);
        }

        self.live = live_now;
        self.actives = actives_now;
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

    /// Global value that will be used on the next DFS (after last refresh).
    #[cfg(test)]
    pub(crate) fn lagged_global(&self) -> (f64, bool) {
        (self.global, self.global_ready)
    }

    #[cfg(test)]
    fn nearest_of(&self, obs: ObserverIndex) -> &[(ObserverIndex, f64)] {
        &self.per_obs[&obs].nearest
    }
}

fn final_of(local: f64, zeta: f64, global: f64) -> f64 {
    zeta * local + (1.0 - zeta) * global
}

fn has_edge(distance: f64, local: f64, zeta: f64, global: f64) -> bool {
    distance < final_of(local, zeta, global)
}

/// Walk the undirected cutoff graph from `obs` and collect one connected component.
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
    // nearest is distance-ascending: once a neighbor is too far, all later ones are too.
    for &(neighbor, distance) in &node.nearest {
        if !has_edge(distance, node.local, zeta, global) {
            break;
        }
        // Idle observers and already-visited nodes are not cluster members.
        if !actives.contains(&neighbor) || processed.contains(&neighbor) {
            continue;
        }
        // Neighbor's local cutoff is required for the mutual-edge check below.
        let Some(other) = per_obs.get(&neighbor) else {
            continue;
        };
        // Edge is mutual: both endpoints must accept the same distance under their own cutoff.
        if has_edge(distance, other.local, zeta, global) {
            dfs_component(
                per_obs, actives, neighbor, zeta, global, component, processed,
            );
        }
    }
}

fn nearest_cmp(a: &(ObserverIndex, f64), b: &(ObserverIndex, f64)) -> std::cmp::Ordering {
    a.1.partial_cmp(&b.1)
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| a.0.cmp(&b.0))
}

fn euclid(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| {
            let d = x - y;
            d * d
        })
        .sum::<f64>()
        .sqrt()
}

fn count_actives(nearest: &[(ObserverIndex, f64)], model: &SdoStreamModel) -> usize {
    nearest
        .iter()
        .filter(|&&(obs, _)| model.is_active(obs))
        .count()
}

fn local_from_nearest(nearest: &[(ObserverIndex, f64)], model: &SdoStreamModel, chi: usize) -> f64 {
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
        let candidate = (cand, euclid(&coords, &ccoords));
        if nearest_cmp(&candidate, &thresh) == std::cmp::Ordering::Less {
            nearest.push(candidate);
            added = true;
        }
    }
    if added {
        nearest.sort_by(nearest_cmp);
    }
}

fn get_nearest_chi_obs(
    model: &SdoStreamModel,
    obs: ObserverIndex,
    chi: usize,
) -> Vec<(ObserverIndex, f64)> {
    model
        .knn_until_active_from_observer(obs, chi, false, true)
        .unwrap_or_default()
}

/// Append missing actives beyond the current list radius until `chi` actives are covered.
fn repair_nearest_chi_obs(
    nearest: &mut Vec<(ObserverIndex, f64)>,
    model: &SdoStreamModel,
    obs: ObserverIndex,
    chi: usize,
) {
    let n = count_actives(nearest, model);
    if n >= chi {
        return;
    }
    let need = chi - n;
    // Inclusive annulus dist ≥ last; empty list searches from 0.
    let min_radius = nearest.last().map(|&(_, d)| d).unwrap_or(0.0);
    // Last neighbor is the only possible re-hit (no coincident observers).
    let k = need + usize::from(!nearest.is_empty());
    let hits = model
        .knn_until_active_from_observer_min(obs, k, false, true, Some(min_radius))
        .unwrap_or_default();
    let last_id = nearest.last().map(|&(id, _)| id);
    let mut added = false;
    for hit in hits {
        if last_id == Some(hit.0) {
            continue;
        }
        nearest.push(hit);
        added = true;
    }
    if added {
        nearest.sort_by(nearest_cmp);
    }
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

    fn idle_between_model() -> (SdoStreamModel, CutoffCache, usize, f64) {
        // k=5, ρ=0.4 → 3 active. Counts pick 0, 1, 2 as active; 0.5 and 10 idle.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.5, 1.0, 2.0, 10.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![10.0, 1.0, 9.0, 8.0, 0.5]),
        };
        let config = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 2, 0.0).with_initial(initial);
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

        let at0 = at_x(&stream, 0.0);
        let at1 = at_x(&stream, 1.0);
        assert_ne!(
            cache.clusters().iter().position(|c| c.contains(&at0)),
            cache.clusters().iter().position(|c| c.contains(&at1))
        );
        assert_eq!(cache.clusters().len(), 2);
    }

    #[test]
    fn second_refresh_uses_lagged_global() {
        let (mut stream, mut cache, chi, zeta) = two_blob_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        let (g1, ready) = cache.lagged_global();
        assert!(ready);
        assert!(g1 > 0.0);

        let g_before_second = g1;
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        let (g2, _) = cache.lagged_global();
        assert!((g2 - g_before_second).abs() < 1e-12);
    }

    #[test]
    fn local_is_chi_th_active_idle_may_sit_in_list() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        stream.fit(0.0);

        let at0 = at_x(&stream, 0.0);
        let at05 = at_x(&stream, 0.5);
        let at1 = at_x(&stream, 1.0);
        let at2 = at_x(&stream, 2.0);
        assert!(!stream.is_active(at05));
        assert!(stream.is_active(at0) && stream.is_active(at1) && stream.is_active(at2));

        // Mixed kNN until χ actives includes the close idle at 0.5.
        let nearest = cache.nearest_of(at0);
        assert!(
            nearest.iter().any(|&(o, _)| o == at05),
            "close idle should be in nearest after new-live insert: {nearest:?}"
        );
        let local = cache.per_obs[&at0].local;
        // χ=2 → 2nd active neighbor of 0 is at 2.0 (d=2); idle 0.5 does not count.
        assert!((local - 2.0).abs() < 1e-12, "chi=2 → d(0,2)=2, got {local}");
    }

    #[test]
    fn idle_to_active_inserts_and_keeps_old_actives() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);

        let at0 = at_x(&stream, 0.0);
        let at05 = at_x(&stream, 0.5);
        let at2 = at_x(&stream, 2.0);
        let before = cache.nearest_of(at0).to_vec();
        assert!(before.iter().any(|&(o, _)| o == at2));

        assert!(stream.set_count(at05, 100.0));
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        stream.fit(0.0);
        assert!(stream.is_active(at05));

        let nearest = cache.nearest_of(at0);
        assert!(nearest.iter().any(|&(o, _)| o == at05));
        assert!(
            nearest.iter().any(|&(o, _)| o == at2),
            "no truncate: former chi-th active stays: {nearest:?}"
        );
        let local = cache.per_obs[&at0].local;
        // χ=2: 0.5 then 1.0 (2 may now be idle). Local is the 2nd active.
        assert!(
            (local - 1.0).abs() < 1e-12,
            "chi=2 after promoting 0.5 → d(0,1)=1, got {local}"
        );
    }

    #[test]
    fn far_new_observer_not_inserted_close_is() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);

        let at0 = at_x(&stream, 0.0);
        let far = stream.insert(vec![100.0], 0.0).unwrap().observer_index;
        let close = stream.insert(vec![0.25], 0.0).unwrap().observer_index;
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);

        let nearest = cache.nearest_of(at0);
        assert!(
            !nearest.iter().any(|&(o, _)| o == far),
            "d=100 > frozen last: {nearest:?}"
        );
        assert!(
            nearest.iter().any(|&(o, _)| o == close),
            "d=0.25 < frozen last: {nearest:?}"
        );
    }

    #[test]
    fn clusters_never_contain_idle() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        stream.fit(0.0);
        for component in cache.clusters() {
            for &obs in component {
                assert!(stream.is_active(obs), "idle {obs} in cluster");
            }
        }
        let covered: usize = cache.clusters().iter().map(|c| c.len()).sum();
        assert_eq!(covered, stream.active_observer_indices().len());
    }

    #[test]
    fn insert_before_remove_keeps_candidate_inside_old_last() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);

        let at0 = at_x(&stream, 0.0);
        let at2 = at_x(&stream, 2.0);
        let last_d = cache.nearest_of(at0).last().expect("nearest").1;
        assert!((last_d - 2.0).abs() < 1e-12);

        let new = stream.replace(at2, vec![1.8], 0.0).unwrap().observer_index;
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);

        let nearest = cache.nearest_of(at0);
        assert!(
            nearest.iter().any(|&(o, _)| o == new),
            "1.8 < old last 2.0 must insert before dropping at2: {nearest:?}"
        );
        assert!(!nearest.iter().any(|&(o, _)| o == at2));
    }

    #[test]
    fn idle_stays_in_nearest_after_repair() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        let at0 = at_x(&stream, 0.0);
        let at05 = at_x(&stream, 0.5);
        assert!(cache.nearest_of(at0).iter().any(|&(o, _)| o == at05));

        assert!(stream.set_count(at_x(&stream, 2.0), 8.0));
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        assert!(
            cache.nearest_of(at0).iter().any(|&(o, _)| o == at05),
            "idle must not be dropped: {:?}",
            cache.nearest_of(at0)
        );
    }

    #[test]
    fn fallback_merges_idle_inside_chi_radius() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);

        let at0 = at_x(&stream, 0.0);
        let at1 = at_x(&stream, 1.0);
        let at2 = at_x(&stream, 2.0);
        // Demote the 2nd-NN active so at0 may drop below chi actives in-list.
        assert!(stream.set_count(at1, 0.0));
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        stream.fit(0.0);
        assert!(!stream.is_active(at1));
        assert!(stream.is_active(at0) && stream.is_active(at2));

        let at05 = at_x(&stream, 0.5);
        let n = cache
            .nearest_of(at0)
            .iter()
            .filter(|&&(o, _)| stream.is_active(o))
            .count();
        assert!(n >= 1);
        assert!(
            cache.nearest_of(at0).iter().any(|&(o, _)| o == at05),
            "include_inactive fallback must keep/merge idle in chi radius: {:?}",
            cache.nearest_of(at0)
        );
        let local = cache.per_obs[&at0].local;
        let fresh = stream.knn_active_from_observer(at0, chi, false).unwrap();
        let expected = if fresh.len() >= chi {
            fresh[chi - 1].1
        } else {
            fresh.last().map(|e| e.1).unwrap_or(0.0)
        };
        assert!(
            (local - expected).abs() < 1e-12,
            "local {local} vs knn_active {expected} ({fresh:?})"
        );
    }

    #[test]
    fn per_obs_covers_idle_observers() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        cache.refresh_clusters(&mut stream, chi, zeta, 0.0);
        stream.fit(0.0);
        let idle = at_x(&stream, 10.0);
        assert!(!stream.is_active(idle));
        assert!(cache.per_obs.contains_key(&idle));
    }
}
