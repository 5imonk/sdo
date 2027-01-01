// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! kNN from a stored observer must match a full sort after many remove/insert cycles.
//! Cutoff ranks are the χ-th / x-th of this list; a wrong k-th here is not a cache bug.

use rand::Rng;
use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdo::{SdoConfig, SdoModel};

fn brute_nth(
    model: &SdoModel,
    obs: sdo::ObserverIndex,
    candidates: &[sdo::ObserverIndex],
    rank: usize,
) -> f64 {
    let mut dists: Vec<f64> = candidates
        .iter()
        .filter(|&&other| other != obs)
        .map(|&other| model.distance_between(obs, other).expect("pair"))
        .collect();
    dists.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(
        dists.len() >= rank,
        "only {} candidates for rank {rank}",
        dists.len()
    );
    dists[rank - 1]
}

fn knn_nth(hits: &[(sdo::ObserverIndex, f64)], rank: usize) -> f64 {
    assert!(
        hits.len() >= rank,
        "knn returned {} hits, need {rank}",
        hits.len()
    );
    for w in hits.windows(2) {
        assert!(
            w[0].1 <= w[1].1 + 1e-12,
            "knn not sorted: {} then {}",
            w[0].1,
            w[1].1
        );
    }
    hits[rank - 1].1
}

#[test]
fn knn_from_observer_matches_brute_force_after_replaces() {
    let k = 128usize;
    let x = 6usize;
    let chi = 13usize;
    let config = SdoConfig::new(k, x, 0.15, 2, 7);
    let mut model = SdoModel::new(&config);
    let mut rng = ChaCha8Rng::seed_from_u64(11);

    for i in 0..k {
        let coords = vec![rng.gen::<f64>(), rng.gen::<f64>()];
        // Decreasing counts so rho leaves a real idle tail.
        model.insert_observer(coords, (k - i) as f64, &i).unwrap();
    }
    model.fit();

    for step in 0..400 {
        let live = model.observer_indices().to_vec();
        let victim = live[step % live.len()];
        assert!(model.remove_observer(victim));
        let coords = vec![rng.gen::<f64>(), rng.gen::<f64>()];
        model
            .insert_observer(coords, (step % 50) as f64 + 1.0, &step)
            .unwrap();
    }
    model.fit();

    let live = model.observer_indices().to_vec();
    let actives: Vec<_> = live
        .iter()
        .copied()
        .filter(|&obs| model.is_active(obs))
        .collect();
    assert!(actives.len() > chi, "actives {}", actives.len());

    for &obs in &live {
        let hits = model.knn_from_observer(obs, x, false).expect("live knn");
        let got = knn_nth(&hits, x);
        let expected = brute_nth(&model, obs, &live, x);
        assert!(
            (got - expected).abs() < 1e-9,
            "obs={obs} knn x-th={got} brute={expected}"
        );
    }

    for &obs in &actives {
        let hits = model
            .knn_active_from_observer(obs, chi, false)
            .expect("active knn");
        let got = knn_nth(&hits, chi);
        let expected = brute_nth(&model, obs, &actives, chi);
        assert!(
            (got - expected).abs() < 1e-9,
            "obs={obs} knn χ-th={got} brute={expected}"
        );
    }
}
