use approx::assert_abs_diff_eq;
use sdostream::{InitialCounts, InitialModelSpec, InitialPoints, ObserverIndex};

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
    SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 2, 0.6).with_initial(fixed_initial())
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
    let bad_chi = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 0, 0.5);
    assert!(bad_chi.validate().is_err());
    let bad_zeta = SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 1, 1.5);
    assert!(bad_zeta.validate().is_err());
    let bad_eps =
        SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 1, 0.5).with_nearest_safeguard(-0.1, 0);
    assert!(bad_eps.validate().is_err());
}

#[test]
fn final_cutoff_matches_zeta_mix() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let actives = active_sorted(&mut clust);
    assert!(!actives.is_empty());
    let obs = actives[0];
    let graph = clust.graph_cutoff(obs).expect("active graph");
    let global = clust.global_cutoff();
    let final_c = clust.final_cutoff(obs).expect("active final");
    let expected = 0.6 * graph + 0.4 * global;
    assert_abs_diff_eq!(final_c, expected, epsilon = 1e-12);
}

#[test]
fn global_is_median_of_active_graph_cutoffs() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let actives = active_sorted(&mut clust);
    let mut graphs: Vec<f64> = actives
        .iter()
        .map(|&obs| clust.graph_cutoff(obs).expect("active"))
        .collect();
    graphs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = graphs.len();
    let expected = if n % 2 == 1 {
        graphs[n / 2]
    } else {
        (graphs[n / 2 - 1] + graphs[n / 2]) / 2.0
    };
    assert_abs_diff_eq!(clust.global_cutoff(), expected, epsilon = 1e-12);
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
    // Idle still has a model-density scale from nearest (active + idle).
    assert!(clust.model().model_density(idle).is_some());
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
    let mut clust = SdoStreamClust::new(config()).unwrap();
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
fn constructs_with_fixed_initial() {
    let clust = SdoStreamClust::new(config()).unwrap();
    assert_eq!(clust.observer_count(), 5);
}
