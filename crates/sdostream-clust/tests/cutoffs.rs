// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use approx::assert_abs_diff_eq;
use rand::SeedableRng;
use sdostream::{median_f64, InitialCounts, InitialModelSpec, InitialPoints, ObserverIndex};

use sdostream_clust::{SdoStreamClust, SdoStreamClustConfig};

fn fixed_initial() -> InitialModelSpec {
    // 1D points at 0,1,2,3,4 with decreasing counts → first three active when rho=0.4
    InitialModelSpec {
        points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0, 4.0]),
        t0: 0.0,
        counts: InitialCounts::Given(vec![10.0, 9.0, 8.0, 1.0, 0.5]),
    }
}

fn config() -> SdoStreamClustConfig {
    let mut cfg = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 3.0, 0.6);
    cfg.stream = cfg.stream.with_initial(fixed_initial());
    cfg
}

fn active_sorted(clust: &mut SdoStreamClust) -> Vec<ObserverIndex> {
    let t0 = clust.config().stream().initial.t0;
    clust.model_mut().fit(t0, &[]);
    let mut actives = clust.model().stream().active_observer_indices();
    actives.sort_unstable();
    actives
}

#[test]
fn rejects_invalid_chi_zeta() {
    let bad_chi = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 0.0, 0.5);
    assert!(bad_chi.validate().is_err());
    let bad_chi_gap = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 2.0, 0.5);
    assert!(bad_chi_gap.validate().is_err());
    let bad_chi_frac = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 3.5, 0.5);
    assert!(bad_chi_frac.validate().is_err());
    let bad_zeta = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 3.0, 1.5);
    assert!(bad_zeta.validate().is_err());
    let bad_e = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 3.0, 0.5).with_e(0);
    assert!(bad_e.validate().is_err());
}

#[test]
fn chi_resolves_proportion_and_absolute() {
    // max(3, floor(0.2 * 20)) = 4
    let cfg = SdoStreamClustConfig::new(20, 3, 0.4, 0, 10.0, 1, 0.2, 0.5);
    assert!(cfg.validate().is_ok());
    assert_eq!(cfg.effective_chi(), 4);
    assert_eq!(cfg.chi(), 0.2);
    // max(3, floor(0.05 * 20)) = 3
    let cfg = SdoStreamClustConfig::new(20, 3, 0.4, 0, 10.0, 1, 0.05, 0.5);
    assert_eq!(cfg.effective_chi(), 3);
    // absolute integer ≥ 3
    let cfg = SdoStreamClustConfig::new(20, 3, 0.4, 0, 10.0, 1, 5.0, 0.5);
    assert_eq!(cfg.effective_chi(), 5);
    let cfg = cfg.with_chi(0.2);
    assert_eq!(cfg.chi(), 0.2);
    assert_eq!(cfg.effective_chi(), 4);
}

#[test]
fn chi_buffer_resolves_count_fraction_and_zeta() {
    // k=20, ρ=0.4 → n_active = 20 − 8 = 12, cap = 11. χ = max(3, floor(0.2·20)) = 4.
    let cfg = SdoStreamClustConfig::new(20, 3, 0.4, 0, 10.0, 1, 0.2, 0.5);
    assert_eq!(cfg.effective_buffer(), 1);
    assert_eq!(cfg.effective_reach(), 5);
    let cfg = cfg.with_chi_buffer(0.5);
    assert_eq!(cfg.effective_buffer(), 2);
    assert_eq!(cfg.effective_reach(), 6);
    // ceil(0.1 · 4) = 1, not 0.
    let cfg = cfg.with_chi_buffer(0.1);
    assert_eq!(cfg.effective_buffer(), 1);
    assert_eq!(cfg.effective_reach(), 5);
    let cfg = cfg.with_chi_buffer(0.0);
    assert_eq!(cfg.effective_buffer(), 0);
    assert!(cfg.validate().is_ok());
    let cfg = cfg.with_chi_buffer(100.0);
    assert_eq!(cfg.effective_reach(), 11);
    let cfg = cfg.with_zeta(1.0);
    assert_eq!(cfg.effective_buffer(), 0);
    assert_eq!(cfg.effective_reach(), 4);
    let bad = SdoStreamClustConfig::new(20, 3, 0.4, 0, 10.0, 1, 0.2, 0.5).with_chi_buffer(-1.0);
    assert!(bad.validate().is_err());
    let bad = SdoStreamClustConfig::new(20, 3, 0.4, 0, 10.0, 1, 0.2, 0.5).with_chi_buffer(1.5);
    assert!(bad.validate().is_err());
}

#[test]
fn final_cutoff_matches_zeta_mix() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let actives = active_sorted(&mut clust);
    assert!(!actives.is_empty());
    let obs = actives[0];
    let graph = clust.graph_cutoff(obs).expect("active graph");
    let chi = clust.model().chi();
    let neighbors = clust
        .model()
        .stream()
        .knn_active_from_observer(obs, chi, false)
        .unwrap_or_default();
    let mut neighbor_cutoffs: Vec<f64> = neighbors
        .iter()
        .filter_map(|&(n, _)| clust.graph_cutoff(n))
        .collect();
    let neighbor_med = median_f64(&mut neighbor_cutoffs);
    let final_c = clust.final_cutoff(obs).expect("active final");
    let expected = 0.6 * graph + 0.4 * neighbor_med;
    assert_abs_diff_eq!(final_c, expected, epsilon = 1e-12);
}

#[test]
fn idle_observer_has_no_graph_cutoff() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let t0 = clust.config().stream().initial.t0;
    clust.model_mut().fit(t0, &[]);
    let idle = clust
        .model()
        .stream()
        .observer_indices()
        .into_iter()
        .find(|&obs| !clust.model().stream().is_active(obs))
        .expect("idle observer");
    assert!(clust.graph_cutoff(idle).is_none());
    assert!(clust.final_cutoff(idle).is_none());
    assert!(clust.cluster_of(idle).is_none());
    // Idle still has a model-density scale from live neighbors.
    clust.model_mut().refresh_density(t0);
    assert!(clust.model().model_density(idle).is_some());
}

/// χ-th (or farthest, if fewer) distance among `others`, using the tree metric.
fn brute_rank(distances: &mut [f64], rank: usize) -> Option<f64> {
    if rank == 0 || distances.is_empty() {
        return None;
    }
    distances.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let d = if distances.len() >= rank {
        distances[rank - 1]
    } else {
        *distances.last()?
    };
    (d.is_finite() && d > 0.0).then_some(d)
}

fn distances_to(
    stream: &sdostream::SdoStreamModel,
    obs: ObserverIndex,
    candidates: &[ObserverIndex],
) -> Vec<f64> {
    candidates
        .iter()
        .filter(|&&other| other != obs)
        .filter_map(|&other| stream.distance_between(obs, other))
        .collect()
}

#[test]
fn after_stream_graph_cutoff_is_chi_th_active_and_density_is_xth_live() {
    // zeta = 1 so final_cutoff == graph_cutoff (no neighbor-median mix).
    // k and χ are in the range where the scatter viz showed the wrong rank.
    let k = 128usize;
    let x = 6usize;
    let chi = 13.0;
    let rho = 0.15;
    let n_rows = 400usize;
    let mut cfg = SdoStreamClustConfig::new(k, x, rho, 7, 500.0, 2, chi, 1.0);
    cfg.stream = cfg.stream.with_target_sampling_rate(1.0);
    let mut clust = SdoStreamClust::new(cfg).unwrap();
    assert_eq!(clust.model().chi(), 13);
    assert_eq!(clust.model().zeta(), 1.0);

    let mut data = Vec::with_capacity(n_rows * 2);
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(11);
    for _ in 0..n_rows {
        data.push(rand::Rng::gen::<f64>(&mut rng));
        data.push(rand::Rng::gen::<f64>(&mut rng));
    }
    let outcomes = clust.learn(&data, n_rows, None).unwrap();
    let n_replaced = outcomes.iter().filter(|o| o.sampled).count();
    assert!(
        n_replaced > k,
        "expected more than one full replacement cycle, got {n_replaced}"
    );

    clust.model_mut().refresh_density(0.0);
    let chi_rank = clust.model().chi();
    let live = clust.model().stream().observer_indices();
    let actives = clust.model().stream().active_observer_indices();
    assert!(actives.len() > chi_rank, "actives {}", actives.len());

    for &obs in &actives {
        let expected = {
            let stream = clust.model().stream();
            let mut dists = distances_to(stream, obs, &actives);
            brute_rank(&mut dists, chi_rank).expect("brute graph")
        };
        let got = clust.graph_cutoff(obs).expect("graph cutoff");
        assert!(
            (got - expected).abs() < 1e-9,
            "obs={obs} graph_cutoff={got} brute χ={chi_rank} → {expected}"
        );
        let final_c = clust.final_cutoff(obs).expect("final");
        assert_abs_diff_eq!(final_c, got, epsilon = 1e-12);
    }

    for &obs in &live {
        let expected = {
            let stream = clust.model().stream();
            let mut dists = distances_to(stream, obs, &live);
            brute_rank(&mut dists, x).expect("brute density")
        };
        let got = clust.model().model_density(obs).expect("density");
        assert!(
            (got - expected).abs() < 1e-9,
            "obs={obs} density={got} brute x={x} → {expected}"
        );
    }
}

#[test]
fn graph_cutoff_is_stable_after_fit() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let actives = active_sorted(&mut clust);
    let obs = actives[0];
    let epoch0 = clust.model().stream().active_epoch();
    let a = clust.graph_cutoff(obs).unwrap();
    let epoch1 = clust.model().stream().active_epoch();
    let b = clust.graph_cutoff(obs).unwrap();
    assert_eq!(epoch0, epoch1);
    assert_abs_diff_eq!(a, b, epsilon = 1e-12);
}

#[test]
fn set_count_dirties_cutoffs_via_epoch() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let actives = active_sorted(&mut clust);
    let obs = actives[0];
    let before = clust.graph_cutoff(obs).unwrap();
    let epoch_before = clust.model().stream().active_epoch();

    // Promote an idle observer so the active set / threshold changes.
    let idle = clust
        .model()
        .stream()
        .observer_indices()
        .into_iter()
        .find(|&o| !clust.model().stream().is_active(o))
        .expect("idle");
    assert!(clust.model_mut().stream_mut().set_count(idle, 100.0));
    let epoch_after = clust.model().stream().active_epoch();
    assert!(epoch_after > epoch_before);

    // Recompute after dirty — may or may not equal previous, but must succeed and use new epoch.
    let after = clust.graph_cutoff(obs);
    assert!(after.is_some() || !clust.model().stream().is_active(obs));
    let _ = before;
}

#[test]
fn fit_assigns_semantic_labels_to_actives() {
    // e=1 so every DFS component (including singletons) counts as a cluster.
    let mut clust = SdoStreamClust::new(config().with_e(1)).unwrap();
    let actives = active_sorted(&mut clust);
    assert!(!clust.clusters().is_empty());
    assert_eq!(clust.clusters().len(), clust.cluster_labels().len());
    for &obs in &actives {
        let label = clust.cluster_of(obs).expect("active labeled");
        assert!(label >= 1);
    }
    let covered: usize = clust.clusters().iter().map(|c| c.len()).sum();
    assert_eq!(covered, actives.len());
}

#[test]
fn default_e_filters_small_components() {
    // One-sided edge case: sizes 1 and 2 with e=3 → no clusters.
    let initial = InitialModelSpec {
        points: InitialPoints::Given(vec![0.0, 1.0, 1.05]),
        t0: 0.0,
        counts: InitialCounts::Given(vec![3.0, 2.0, 1.0]),
    };
    let mut cfg = SdoStreamClustConfig::new(3, 2, 0.0, 0, 10.0, 1, 3.0, 1.0);
    cfg.stream = cfg.stream.with_initial(initial);
    cfg = cfg.with_e(3);
    let mut clust = SdoStreamClust::new(cfg).unwrap();
    clust.model_mut().fit(0.0, &[]);
    assert!(clust.clusters().is_empty());
    assert!(clust.cluster_labels().is_empty());
}

#[test]
fn constructs_with_fixed_initial() {
    let clust = SdoStreamClust::new(config()).unwrap();
    assert_eq!(clust.observer_count(), 5);
}

fn eight_points() -> InitialModelSpec {
    InitialModelSpec {
        points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3, 10.0, 10.1, 10.2, 10.3]),
        t0: 0.0,
        counts: InitialCounts::Given(vec![8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
    }
}

#[test]
fn zeta_one_ignores_buffer_so_lists_stay_at_chi() {
    let mut cfg = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 1.0);
    cfg.stream = cfg.stream.with_initial(eight_points());
    cfg = cfg.with_chi_buffer(5.0);
    assert_eq!(cfg.effective_reach(), 3);
    let mut clust = SdoStreamClust::new(cfg).unwrap();
    clust.model_mut().fit(0.0, &[]);
    let obs = clust.model().stream().active_observer_indices()[0];
    let list = clust
        .model()
        .stream()
        .active_graph_neighbors(obs, 20)
        .expect("active graph");
    assert_eq!(list.len(), 3);
}

#[test]
fn buffer_lists_the_other_blob_without_merging_it() {
    // ζ = 0 → final is the neighbor-median, about the local spacing (~0.3).
    // reach = χ+1 = 4, so each blob's list contains the other blob (~10 away).
    // That candidate is not an edge. With buffer 0 the other blob is not even a candidate.
    let mut wide = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0);
    wide.stream = wide.stream.with_initial(eight_points());
    wide = wide.with_chi_buffer(1.0).with_e(1);
    let mut clust = SdoStreamClust::new(wide).unwrap();
    clust.model_mut().fit(0.0, &[]);
    let obs = clust
        .model()
        .stream()
        .active_observer_indices()
        .into_iter()
        .find(|&o| {
            clust
                .model()
                .stream()
                .coords(o)
                .is_some_and(|c| c[0].abs() < 1e-9)
        })
        .unwrap();
    let list = clust
        .model()
        .stream()
        .active_graph_neighbors(obs, 20)
        .unwrap();
    assert_eq!(list.len(), 4);
    assert!(list.iter().any(|(_, d)| *d > 5.0));
    assert_eq!(clust.clusters().len(), 2);

    let mut tight = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0);
    tight.stream = tight.stream.with_initial(eight_points());
    tight = tight.with_chi_buffer(0.0).with_e(1);
    let mut clust = SdoStreamClust::new(tight).unwrap();
    clust.model_mut().fit(0.0, &[]);
    let obs = clust
        .model()
        .stream()
        .active_observer_indices()
        .into_iter()
        .find(|&o| {
            clust
                .model()
                .stream()
                .coords(o)
                .is_some_and(|c| c[0].abs() < 1e-9)
        })
        .unwrap();
    let list = clust
        .model()
        .stream()
        .active_graph_neighbors(obs, 20)
        .unwrap();
    assert_eq!(list.len(), 3);
    assert!(list.iter().all(|(_, d)| *d < 1.0));
    assert_eq!(clust.clusters().len(), 2);
}
