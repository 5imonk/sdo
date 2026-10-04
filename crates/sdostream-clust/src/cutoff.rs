use std::collections::{HashMap, HashSet};

use sdo::ObserverIndex;
use sdostream::SdoStreamModel;

#[derive(Debug, Clone)]
struct ObserverCutoff {
    /// χ-th active-neighbor distance (clustering / DFS graph).
    graph_cutoff: f64,
    /// Distance to the x-th other observer (active + idle); model-density scale.
    model_density: f64,
    /// Distance-ascending neighbors (active and idle); not truncated.
    nearest: Vec<(ObserverIndex, f64)>,
}

/// Fraction of `radius_safeguard` used as the coverage/DFS-growth trigger.
const COVERAGE_TRIGGER_FRAC: f64 = 0.25;

/// Per-observer nearest / graph / density cutoffs, lagged global median, and DFS components.
#[derive(Debug, Clone)]
pub(crate) struct CutoffCache {
    per_obs: HashMap<ObserverIndex, ObserverCutoff>,
    /// This epoch's local median; used as lagged global for the next coverage fill.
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

    fn ensure_refreshed(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        x: usize,
        zeta: f64,
        e: usize,
        radius_safeguard: f64,
        chi_safeguard: usize,
        now: f64,
    ) {
        model.fit(now);
        if model.active_epoch() == self.seen_epoch && !self.per_obs.is_empty() {
            return;
        }
        self.refresh_clusters(model, chi, x, zeta, e, radius_safeguard, chi_safeguard, now);
    }

    /// Repair nearest lists, refresh graph/density cutoffs and global, then run DFS clusters.
    ///
    /// Only components with at least `e` active observers are stored as clusters.
    pub(crate) fn refresh_clusters(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        x: usize,
        zeta: f64,
        e: usize,
        radius_safeguard: f64,
        chi_safeguard: usize,
        now: f64,
    ) {
        model.fit(now);

        let mut global_alt = self.global;
        if !self.global_ready {
            // No lagged global yet: χ-seed cutoffs, then coverage with that seed.
            self.repair_and_ensure_nearest(model, chi, x, chi_safeguard, radius_safeguard, None);
            global_alt = self.median_graph_cutoff();
            self.repair_and_ensure_nearest(
                model,
                chi,
                x,
                chi_safeguard,
                radius_safeguard,
                Some(global_alt),
            );
        } else {
            self.repair_and_ensure_nearest(
                model,
                chi,
                x,
                chi_safeguard,
                radius_safeguard,
                Some(global_alt),
            );
        }

        self.seen_epoch = model.active_epoch();
        self.clusters.clear();

        // Stable order so DFS components are deterministic.
        let mut actives: Vec<ObserverIndex> = self.actives.iter().copied().collect();
        actives.sort_unstable();

        let global_new = self.median_graph_cutoff();
        let trigger_r = global_alt * (1.0 + COVERAGE_TRIGGER_FRAC * radius_safeguard);
        let global_for_dfs = if global_new > trigger_r {
            global_alt
        } else {
            global_new
        };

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
            if component.len() >= e {
                self.clusters.push(component);
            }
        }

        self.global = global_new;
        self.global_ready = true;
    }

    fn median_graph_cutoff(&self) -> f64 {
        let mut values: Vec<f64> = self
            .actives
            .iter()
            .filter_map(|o| self.per_obs.get(o).map(|c| c.graph_cutoff))
            .collect();
        median_f64(&mut values)
    }

    /// Incremental repair plus coverage fill of per-observer nearest lists.
    ///
    /// `global = None` seeds new lists with χ-kNN (warmup). `Some(g)` range-fills
    /// to `g·(1+ε)` when the list does not yet reach `g·(1+0.25ε)`.
    /// Recomputes `graph_cutoff` and `model_density` from `nearest` in one pass.
    fn repair_and_ensure_nearest(
        &mut self,
        model: &SdoStreamModel,
        chi: usize,
        x: usize,
        chi_safeguard: usize,
        radius_safeguard: f64,
        global: Option<f64>,
    ) {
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
        let seed_chi = chi.saturating_add(chi_safeguard);
        for &obs in &live_now {
            if self.per_obs.contains_key(&obs) {
                continue;
            }
            let mut nearest = if global.is_some() {
                Vec::new()
            } else {
                get_nearest_chi_obs(model, obs, seed_chi)
            };
            insert_candidates(&mut nearest, model, obs, &to_insert);
            self.per_obs.insert(
                obs,
                ObserverCutoff {
                    graph_cutoff: 0.0,
                    model_density: 0.0,
                    nearest,
                },
            );
        }

        self.live = live_now;
        self.actives = actives_now;

        if let Some(global) = global {
            let need_chi = chi.saturating_add(chi_safeguard);
            let trigger_r = global * (1.0 + COVERAGE_TRIGGER_FRAC * radius_safeguard);
            let cover_r = global * (1.0 + radius_safeguard);
            let live = self.live.clone();
            let observers: Vec<ObserverIndex> = self.per_obs.keys().copied().collect();
            for obs in observers {
                let others_active = self.actives.len() - usize::from(self.actives.contains(&obs));
                let Some(cutoff) = self.per_obs.get_mut(&obs) else {
                    continue;
                };
                let last = cutoff.nearest.last().map(|&(_, d)| d);
                let n_active = count_actives(&cutoff.nearest, model);
                let enough_actives = n_active >= need_chi.min(others_active);
                let listed: HashSet<ObserverIndex> =
                    cutoff.nearest.iter().map(|&(o, _)| o).collect();
                let missing_live = live.iter().any(|o| *o != obs && !listed.contains(o));
                let need_ball = last.map(|d| d < trigger_r).unwrap_or(true) && missing_live;

                if !need_ball && enough_actives {
                    continue;
                }
                if need_ball {
                    fill_nearest_ball(&mut cutoff.nearest, model, obs, last, cover_r);
                }
                let n_active = count_actives(&cutoff.nearest, model);
                if n_active < need_chi.min(others_active) {
                    repair_nearest_chi_obs(&mut cutoff.nearest, model, obs, need_chi);
                }
            }
        }

        recompute_cutoffs_from_nearest(&mut self.per_obs, model, chi, x);
    }

    pub(crate) fn graph_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        chi: usize,
        x: usize,
        zeta: f64,
        e: usize,
        radius_safeguard: f64,
        chi_safeguard: usize,
        now: f64,
    ) -> Option<f64> {
        model.fit(now);
        if !model.is_active(obs) {
            return None;
        }
        self.ensure_refreshed(model, chi, x, zeta, e, radius_safeguard, chi_safeguard, now);
        self.per_obs.get(&obs).map(|o| o.graph_cutoff)
    }

    pub(crate) fn global_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        x: usize,
        zeta: f64,
        e: usize,
        radius_safeguard: f64,
        chi_safeguard: usize,
        now: f64,
    ) -> f64 {
        self.ensure_refreshed(model, chi, x, zeta, e, radius_safeguard, chi_safeguard, now);
        self.global
    }

    pub(crate) fn final_cutoff(
        &mut self,
        model: &mut SdoStreamModel,
        obs: ObserverIndex,
        chi: usize,
        x: usize,
        zeta: f64,
        e: usize,
        radius_safeguard: f64,
        chi_safeguard: usize,
        now: f64,
    ) -> Option<f64> {
        let graph =
            self.graph_cutoff(model, obs, chi, x, zeta, e, radius_safeguard, chi_safeguard, now)?;
        let global = self.global;
        Some(zeta * graph + (1.0 - zeta) * global)
    }

    pub(crate) fn clusters(&self) -> &[Vec<ObserverIndex>] {
        &self.clusters
    }

    /// Stored model-density cutoff (x-th other live observer, active + idle).
    pub(crate) fn model_density(&self, obs: ObserverIndex) -> Option<f64> {
        let d = self.per_obs.get(&obs)?.model_density;
        if d.is_finite() && d > 0.0 {
            Some(d)
        } else {
            None
        }
    }

    /// Up to `x` nearest other observers from the cache (active + idle).
    pub(crate) fn nearest_x(
        &self,
        obs: ObserverIndex,
        x: usize,
    ) -> Option<&[(ObserverIndex, f64)]> {
        let nearest = &self.per_obs.get(&obs)?.nearest;
        if nearest.is_empty() || x == 0 {
            return None;
        }
        Some(&nearest[..x.min(nearest.len())])
    }

    /// Repair per-observer nearest lists after sample/replace so graph/density cutoffs
    /// reflect the current live set (χ + coverage lists, active + idle). Does not rebuild
    /// DFS clusters / labels.
    pub(crate) fn refresh_density_neighbors(
        &mut self,
        model: &mut SdoStreamModel,
        chi: usize,
        x: usize,
        radius_safeguard: f64,
        chi_safeguard: usize,
        now: f64,
    ) {
        model.fit(now);
        let global = if self.global_ready {
            Some(self.global)
        } else {
            self.repair_and_ensure_nearest(model, chi, x, chi_safeguard, radius_safeguard, None);
            Some(self.median_graph_cutoff())
        };
        self.repair_and_ensure_nearest(model, chi, x, chi_safeguard, radius_safeguard, global);
        self.seen_epoch = model.active_epoch();
    }

    /// This epoch's global median (lagged into the next coverage fill).
    #[cfg(test)]
    pub(crate) fn lagged_global(&self) -> (f64, bool) {
        (self.global, self.global_ready)
    }

    #[cfg(test)]
    fn nearest_of(&self, obs: ObserverIndex) -> &[(ObserverIndex, f64)] {
        &self.per_obs[&obs].nearest
    }

    #[cfg(test)]
    fn shrink_nearest(&mut self, obs: ObserverIndex, keep: usize) {
        if let Some(cutoff) = self.per_obs.get_mut(&obs) {
            cutoff.nearest.truncate(keep);
        }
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
        if !has_edge(distance, node.graph_cutoff, zeta, global) {
            break;
        }
        // Idle observers and already-visited nodes are not cluster members.
        if !actives.contains(&neighbor) || processed.contains(&neighbor) {
            continue;
        }
        // Neighbor's graph cutoff is required for the mutual-edge check below.
        let Some(other) = per_obs.get(&neighbor) else {
            continue;
        };
        // Edge is mutual: both endpoints must accept the same distance under their own cutoff.
        if has_edge(distance, other.graph_cutoff, zeta, global) {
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

fn recompute_cutoffs_from_nearest(
    per_obs: &mut HashMap<ObserverIndex, ObserverCutoff>,
    model: &SdoStreamModel,
    chi: usize,
    x: usize,
) {
    for cutoff in per_obs.values_mut() {
        cutoff.graph_cutoff = graph_cutoff_from_nearest(&cutoff.nearest, model, chi);
        cutoff.model_density = model_density_from_nearest(&cutoff.nearest, x);
    }
}

/// χ-th active neighbor distance from a distance-sorted nearest list.
fn graph_cutoff_from_nearest(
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

/// Distance to the x-th other observer (active + idle); caps to last available.
fn model_density_from_nearest(nearest: &[(ObserverIndex, f64)], x: usize) -> f64 {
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
    // Exclusive annulus min < dist; empty list uses unrestricted k-NN (incl. dist = 0).
    let min_radius = nearest.last().map(|&(_, d)| d);
    let hits = model
        .knn_until_active_from_observer_min(obs, need, false, true, min_radius, None)
        .unwrap_or_default();
    merge_hits(nearest, hits);
}

/// All live observers in `(last, cover_r]` (prefix of the global ball).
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
    use std::collections::HashSet;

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
        // Two tight groups of 4 (so χ=3 stays intra-blob); zeta=0 → final=global.
        // Intra-blob d≈0.1 < global; inter-blob d≈10 does not connect.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3, 10.0, 10.1, 10.2, 10.3]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        (stream, CutoffCache::new(), config.effective_chi(), config.zeta)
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
        // k=6, ρ=0.4 → 4 active (χ=3 needs ≥3 other actives). Idle at 0.5 and 10.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.5, 1.0, 2.0, 3.0, 10.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![10.0, 1.0, 9.0, 8.0, 7.0, 0.5]),
        };
        let config = SdoStreamClustConfig::new(6, 3, 0.4, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        (stream, CutoffCache::new(), config.effective_chi(), config.zeta)
    }

    fn refresh(cache: &mut CutoffCache, stream: &mut SdoStreamModel, chi: usize, zeta: f64) {
        let x = stream.x();
        // e=1: unit tests assert DFS topology including singleton components.
        cache.refresh_clusters(stream, chi, x, zeta, 1, 0.2, 0, 0.0);
    }

    #[test]
    fn two_separated_groups_two_components() {
        let (mut stream, mut cache, chi, zeta) = two_blob_model();
        refresh(&mut cache, &mut stream, chi, zeta);
        assert_eq!(cache.clusters().len(), 2);
        let sizes: Vec<usize> = cache.clusters().iter().map(|c| c.len()).collect();
        assert!(sizes.contains(&4) && sizes.iter().filter(|&&s| s == 4).count() == 2);
    }

    #[test]
    fn min_component_size_e_filters_small_clusters() {
        let (mut stream, mut cache, chi, zeta) = two_blob_model();
        let x = stream.x();
        cache.refresh_clusters(&mut stream, chi, x, zeta, 5, 0.2, 0, 0.0);
        assert!(
            cache.clusters().is_empty(),
            "size-4 components must be dropped when e=5"
        );
        cache.refresh_clusters(&mut stream, chi, x, zeta, 4, 0.2, 0, 0.0);
        assert_eq!(cache.clusters().len(), 2);
    }

    #[test]
    fn dense_group_one_component() {
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        // zeta=0, chi=2 → final = median(locals) ≈ 1.5; unit steps connect as one chain.
        let config = SdoStreamClustConfig::new(4, 2, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let mut cache = CutoffCache::new();
        cache.refresh_clusters(
            &mut stream,
            config.effective_chi(),
            config.stream.x(),
            config.zeta,
            1,
            0.2,
            0,
            0.0,
        );
        assert_eq!(cache.clusters().len(), 1);
        assert_eq!(cache.clusters()[0].len(), 4);
    }

    #[test]
    fn one_sided_final_blocks_edge() {
        // zeta=1: final = graph_cutoff. Observer at 0 sees 1 within its final, but 1's
        // graph_cutoff equals d(0,1) so the mutual check fails → 0 stays separate from {1, 1.05}.
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 1.0, 1.05]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![3.0, 2.0, 1.0]),
        };
        let config = SdoStreamClustConfig::new(3, 2, 0.0, 0, 10.0, 1, 3.0, 1.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let mut cache = CutoffCache::new();
        cache.refresh_clusters(
            &mut stream,
            config.effective_chi(),
            config.stream.x(),
            config.zeta,
            1,
            0.2,
            0,
            0.0,
        );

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
        refresh(&mut cache, &mut stream, chi, zeta);
        let (g1, ready) = cache.lagged_global();
        assert!(ready);
        assert!(g1 > 0.0);

        let g_before_second = g1;
        refresh(&mut cache, &mut stream, chi, zeta);
        let (g2, _) = cache.lagged_global();
        assert!((g2 - g_before_second).abs() < 1e-12);
    }

    #[test]
    fn local_is_chi_th_active_idle_may_sit_in_list() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        refresh(&mut cache, &mut stream, chi, zeta);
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
        let graph = cache.per_obs[&at0].graph_cutoff;
        // χ=3 → 3rd active neighbor of 0 is at 3.0 (d=3); idle 0.5 does not count.
        assert!((graph - 3.0).abs() < 1e-12, "chi=3 → d(0,3)=3, got {graph}");
        // x=3 → 3rd any neighbor of 0 among {0.5,1,2,3,10} is at 2.0.
        let density = cache.per_obs[&at0].model_density;
        assert!(
            (density - 2.0).abs() < 1e-12,
            "model_density x=3 → d=2, got {density}"
        );
    }

    #[test]
    fn idle_to_active_inserts_and_keeps_old_actives() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        refresh(&mut cache, &mut stream, chi, zeta);

        let at0 = at_x(&stream, 0.0);
        let at05 = at_x(&stream, 0.5);
        let at2 = at_x(&stream, 2.0);
        let before = cache.nearest_of(at0).to_vec();
        assert!(before.iter().any(|&(o, _)| o == at2));

        assert!(stream.set_count(at05, 100.0));
        refresh(&mut cache, &mut stream, chi, zeta);
        stream.fit(0.0);
        assert!(stream.is_active(at05));

        let nearest = cache.nearest_of(at0);
        assert!(nearest.iter().any(|&(o, _)| o == at05));
        assert!(
            nearest.iter().any(|&(o, _)| o == at2),
            "no truncate: former chi-th active stays: {nearest:?}"
        );
        let graph = cache.per_obs[&at0].graph_cutoff;
        // χ=3 after promoting 0.5: actives near 0 include 0.5,1,2 → 3rd at d=2.
        assert!(
            (graph - 2.0).abs() < 1e-12,
            "chi=3 after promoting 0.5 → d(0,2)=2, got {graph}"
        );
    }

    #[test]
    fn far_new_observer_not_inserted_close_is() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        refresh(&mut cache, &mut stream, chi, zeta);

        let at0 = at_x(&stream, 0.0);
        let far = stream.insert(vec![100.0], 0.0).unwrap().observer_index;
        let close = stream.insert(vec![0.25], 0.0).unwrap().observer_index;
        refresh(&mut cache, &mut stream, chi, zeta);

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
        refresh(&mut cache, &mut stream, chi, zeta);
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
        refresh(&mut cache, &mut stream, chi, zeta);

        let at0 = at_x(&stream, 0.0);
        let at3 = at_x(&stream, 3.0);
        let last_d = cache.nearest_of(at0).last().expect("nearest").1;
        assert!((last_d - 3.0).abs() < 1e-12);

        let new = stream.replace(at3, vec![1.8], 0.0).unwrap().observer_index;
        refresh(&mut cache, &mut stream, chi, zeta);

        let nearest = cache.nearest_of(at0);
        assert!(
            nearest.iter().any(|&(o, _)| o == new),
            "1.8 < old last 3.0 must insert before dropping at3: {nearest:?}"
        );
        assert!(!nearest.iter().any(|&(o, _)| o == at3));
    }

    #[test]
    fn idle_stays_in_nearest_after_repair() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        refresh(&mut cache, &mut stream, chi, zeta);
        let at0 = at_x(&stream, 0.0);
        let at05 = at_x(&stream, 0.5);
        assert!(cache.nearest_of(at0).iter().any(|&(o, _)| o == at05));

        assert!(stream.set_count(at_x(&stream, 2.0), 8.0));
        refresh(&mut cache, &mut stream, chi, zeta);
        assert!(
            cache.nearest_of(at0).iter().any(|&(o, _)| o == at05),
            "idle must not be dropped: {:?}",
            cache.nearest_of(at0)
        );
    }

    #[test]
    fn fallback_merges_idle_inside_chi_radius() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        refresh(&mut cache, &mut stream, chi, zeta);

        let at0 = at_x(&stream, 0.0);
        let at1 = at_x(&stream, 1.0);
        let at2 = at_x(&stream, 2.0);
        // Demote the 2nd-NN active so at0 may drop below chi actives in-list.
        assert!(stream.set_count(at1, 0.0));
        refresh(&mut cache, &mut stream, chi, zeta);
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
        let graph = cache.per_obs[&at0].graph_cutoff;
        let fresh = stream.knn_active_from_observer(at0, chi, false).unwrap();
        let expected = if fresh.len() >= chi {
            fresh[chi - 1].1
        } else {
            fresh.last().map(|e| e.1).unwrap_or(0.0)
        };
        assert!(
            (graph - expected).abs() < 1e-12,
            "graph_cutoff {graph} vs knn_active {expected} ({fresh:?})"
        );
    }

    #[test]
    fn per_obs_covers_idle_observers() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        refresh(&mut cache, &mut stream, chi, zeta);
        stream.fit(0.0);
        let idle = at_x(&stream, 10.0);
        assert!(!stream.is_active(idle));
        assert!(cache.per_obs.contains_key(&idle));
    }

    #[test]
    fn dfs_connects_pairs_when_chi_reaches_bridge() {
        // Two close pairs 0.7 apart. χ=3 includes the cross-pair bridge in nearest,
        // so DFS connects all four (no far outliers — they would inflate global under ζ=0).
        let initial = InitialModelSpec {
            points: InitialPoints::Given(vec![0.0, 0.1, 0.8, 0.9]),
            t0: 0.0,
            counts: InitialCounts::Given(vec![4.0, 3.0, 2.0, 1.0]),
        };
        let config = SdoStreamClustConfig::new(4, 3, 0.0, 0, 10.0, 1, 3.0, 0.0).with_initial(initial);
        let mut rng = ChaCha8Rng::seed_from_u64(0);
        let mut stream = SdoStreamModel::from_initial(&config.stream, &mut rng).unwrap();
        let mut cache = CutoffCache::new();
        refresh(&mut cache, &mut stream, config.effective_chi(), config.zeta);
        stream.fit(0.0);

        assert_eq!(cache.clusters().len(), 1);
        assert_eq!(cache.clusters()[0].len(), 4);
    }

    #[test]
    fn nearest_prefix_covers_global_ball_and_chi_actives() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        refresh(&mut cache, &mut stream, chi, zeta);
        stream.fit(0.0);
        let (global, _) = cache.lagged_global();
        for &obs in &stream.observer_indices() {
            let coords = stream.coords(obs).unwrap();
            let nearest = cache.nearest_of(obs);
            let listed: HashSet<_> = nearest.iter().map(|&(o, _)| o).collect();
            for &other in &stream.observer_indices() {
                if other == obs {
                    continue;
                }
                let d = euclid(&coords, &stream.coords(other).unwrap());
                if d < global {
                    assert!(
                        listed.contains(&other),
                        "obs {obs} missing {other} at d={d} < global={global}; nearest={nearest:?}"
                    );
                }
            }
            let n_active = nearest
                .iter()
                .filter(|&&(o, _)| stream.is_active(o))
                .count();
            let others =
                stream.active_observer_indices().len() - usize::from(stream.is_active(obs));
            assert!(
                n_active >= chi.min(others),
                "obs {obs} has {n_active} actives"
            );
        }
    }

    #[test]
    fn shrink_below_global_repairs_ball() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        let x = stream.x();
        cache.refresh_clusters(&mut stream, chi, x, zeta, 1, 0.0, 0, 0.0);
        stream.fit(0.0);
        let (global, _) = cache.lagged_global();
        let at0 = at_x(&stream, 0.0);
        cache.shrink_nearest(at0, 1);
        let last = cache.nearest_of(at0).last().expect("kept one").1;
        assert!(last < global, "last={last} global={global}");
        cache.refresh_clusters(&mut stream, chi, x, zeta, 1, 0.0, 0, 0.0);
        let nearest = cache.nearest_of(at0);
        let listed: HashSet<_> = nearest.iter().map(|&(o, _)| o).collect();
        let coords = stream.coords(at0).unwrap();
        for &other in &stream.observer_indices() {
            if other == at0 {
                continue;
            }
            let d = euclid(&coords, &stream.coords(other).unwrap());
            if d < global {
                assert!(
                    listed.contains(&other),
                    "missing {other} d={d} after repair; nearest={nearest:?}"
                );
            }
        }
    }

    #[test]
    fn insert_after_first_refresh_fills_from_range_ball() {
        let (mut stream, mut cache, chi, zeta) = idle_between_model();
        refresh(&mut cache, &mut stream, chi, zeta);
        let (ready_global, ready) = cache.lagged_global();
        assert!(ready && ready_global > 0.0);

        let at0 = at_x(&stream, 0.0);
        let close = stream.insert(vec![0.25], 0.0).unwrap().observer_index;
        refresh(&mut cache, &mut stream, chi, zeta);
        stream.fit(0.0);

        assert!(
            cache.nearest_of(at0).iter().any(|&(o, _)| o == close),
            "existing list should pick up close insert: {:?}",
            cache.nearest_of(at0)
        );
        let listed: HashSet<_> = cache.nearest_of(close).iter().map(|&(o, _)| o).collect();
        assert!(
            listed.contains(&at0),
            "new observer is range-filled, not χ-seeded only: {:?}",
            cache.nearest_of(close)
        );
        let (global, _) = cache.lagged_global();
        let coords = stream.coords(close).unwrap();
        for &other in &stream.observer_indices() {
            if other == close {
                continue;
            }
            let d = euclid(&coords, &stream.coords(other).unwrap());
            if d < global {
                assert!(
                    listed.contains(&other),
                    "new obs missing {other} d={d} < global={global}; nearest={:?}",
                    cache.nearest_of(close)
                );
            }
        }
    }
}
