use approx::assert_abs_diff_eq;
use sdostream::{
    ActiveTreeStrategy, InitialCounts, InitialModelSpec, InitialPoints, ObserverIndex,
};

use sdostream_clust::{SdoStreamClust, SdoStreamClustConfig};

fn fixed_initial() -> InitialModelSpec {
    // 1D points at 0,1,2,3,4 with decreasing counts → first three active when rho=0.4
    InitialModelSpec {
        points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0, 4.0]),
        t0: 0.0,
        counts: InitialCounts::Given(vec![10.0, 9.0, 8.0, 1.0, 0.5]),
    }
}

fn config_with(kind: ActiveTreeStrategy) -> SdoStreamClustConfig {
    SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 2, 0.6)
        .with_initial(fixed_initial())
        .with_tree_kind(kind)
}

fn active_sorted(clust: &mut SdoStreamClust) -> Vec<ObserverIndex> {
    clust.model_mut().stream_mut().ensure_active_threshold();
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
}

#[test]
fn final_cutoff_matches_zeta_mix() {
    let mut clust = SdoStreamClust::new(config_with(ActiveTreeStrategy::Active)).unwrap();
    let actives = active_sorted(&mut clust);
    assert!(!actives.is_empty());
    let obs = actives[0];
    let local = clust.local_cutoff(obs).expect("active local");
    let global = clust.global_cutoff();
    let final_c = clust.final_cutoff(obs).expect("active final");
    let expected = 0.6 * local + 0.4 * global;
    assert_abs_diff_eq!(final_c, expected, epsilon = 1e-12);
}

#[test]
fn global_is_median_of_active_locals() {
    let mut clust = SdoStreamClust::new(config_with(ActiveTreeStrategy::Live)).unwrap();
    let actives = active_sorted(&mut clust);
    let mut locals: Vec<f64> = actives
        .iter()
        .map(|&obs| clust.local_cutoff(obs).expect("active"))
        .collect();
    locals.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = locals.len();
    let expected = if n % 2 == 1 {
        locals[n / 2]
    } else {
        (locals[n / 2 - 1] + locals[n / 2]) / 2.0
    };
    assert_abs_diff_eq!(clust.global_cutoff(), expected, epsilon = 1e-12);
}

#[test]
fn idle_observer_has_no_local_cutoff() {
    let mut clust = SdoStreamClust::new(config_with(ActiveTreeStrategy::Active)).unwrap();
    clust.model_mut().stream_mut().ensure_active_threshold();
    let idle = clust
        .model()
        .stream()
        .observer_indices()
        .into_iter()
        .find(|&obs| !clust.model().stream().is_active(obs))
        .expect("idle observer");
    assert!(clust.local_cutoff(idle).is_none());
    assert!(clust.final_cutoff(idle).is_none());
}

#[test]
fn local_cutoff_is_lazy_cached() {
    let mut clust = SdoStreamClust::new(config_with(ActiveTreeStrategy::Active)).unwrap();
    let actives = active_sorted(&mut clust);
    let obs = actives[0];
    let epoch0 = clust.model().stream().active_epoch();
    let a = clust.local_cutoff(obs).unwrap();
    let epoch1 = clust.model().stream().active_epoch();
    let b = clust.local_cutoff(obs).unwrap();
    assert_eq!(epoch0, epoch1);
    assert_abs_diff_eq!(a, b, epsilon = 1e-12);
}

#[test]
fn set_count_dirties_cutoffs_via_epoch() {
    let mut clust = SdoStreamClust::new(config_with(ActiveTreeStrategy::Active)).unwrap();
    let actives = active_sorted(&mut clust);
    let obs = actives[0];
    let before = clust.local_cutoff(obs).unwrap();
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
    let after = clust.local_cutoff(obs);
    assert!(after.is_some() || !clust.model().stream().is_active(obs));
    let _ = before;
}

#[test]
fn cutoff_parity_across_tree_strategies() {
    let kinds = [
        ActiveTreeStrategy::Live,
        ActiveTreeStrategy::Active,
        ActiveTreeStrategy::ActiveFullRebuild,
    ];
    let mut globals = Vec::new();
    let mut locals_per_kind = Vec::new();

    for &kind in &kinds {
        let mut clust = SdoStreamClust::new(config_with(kind)).unwrap();
        let actives = active_sorted(&mut clust);
        let locals: Vec<(ObserverIndex, f64)> = actives
            .iter()
            .map(|&obs| (obs, clust.local_cutoff(obs).unwrap()))
            .collect();
        let global = clust.global_cutoff();
        globals.push(global);
        locals_per_kind.push(locals);
    }

    for i in 1..kinds.len() {
        assert_abs_diff_eq!(globals[0], globals[i], epsilon = 1e-12);
        assert_eq!(locals_per_kind[0].len(), locals_per_kind[i].len());
        for ((o0, l0), (o1, l1)) in locals_per_kind[0]
            .iter()
            .zip(locals_per_kind[i].iter())
        {
            assert_eq!(o0, o1);
            assert_abs_diff_eq!(l0, l1, epsilon = 1e-12);
        }
    }
}

#[test]
fn all_three_strategies_construct() {
    for kind in [
        ActiveTreeStrategy::Live,
        ActiveTreeStrategy::Active,
        ActiveTreeStrategy::ActiveFullRebuild,
    ] {
        let clust = SdoStreamClust::new(config_with(kind)).unwrap();
        assert_eq!(clust.config().tree_kind(), kind);
        assert_eq!(clust.observer_count(), 5);
    }
}
