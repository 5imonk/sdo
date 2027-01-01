// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Golden-Referenztest für `sdostream-clust`.
//!
//! Dieser Test läuft auf einem festen Datensatz mit fester Konfiguration und
//! fester RNG-Seed. Er sichert das aktuelle Verhalten (Cluster, Labels,
//! Outlier-Scores, Sampling-Entscheidungen) ab. Jede spätere Änderung am Code
//! muss identische Ergebnisse liefern, andernfalls schlägt dieser Test fehl.
//!
//! Siehe auch: PR 0 — "Zuerst absichern, dann aufräumen" (AGENTS.md).

use approx::assert_abs_diff_eq;
use sdostream::{InitialCounts, InitialModelSpec, InitialPoints};

use sdostream_clust::{SdoStreamClust, SdoStreamClustConfig};

/// Feste Konfiguration für den Golden-Lauf.
///
/// k=8, x=3, ρ=0.0 (alle aktiv), seed=0, T=10.0, d=1
/// χ=3, ζ=0.0, buffer=0.0, e=3
/// Zwei Blobs bei 0.0-0.3 und 10.0-10.3 mit sinkenden Counts.
fn golden_config() -> SdoStreamClustConfig {
    let initial = InitialModelSpec {
        points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3, 10.0, 10.1, 10.2, 10.3]),
        t0: 0.0,
        counts: InitialCounts::Given(vec![8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
    };
    let mut cfg = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0);
    cfg.stream = cfg.stream.with_initial(initial);
    cfg
}

/// Aktive Beobachter, sortiert nach Observer-Index (deterministisch).
fn active_sorted(clust: &SdoStreamClust) -> Vec<usize> {
    let mut actives: Vec<_> = clust
        .model()
        .stream()
        .active_observer_indices()
        .into_iter()
        .collect();
    actives.sort_unstable();
    actives
}

#[test]
fn golden_initial_clusters() {
    let mut clust = SdoStreamClust::new(golden_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);

    // Genau zwei Cluster (zwei räumlich getrennte Blobs).
    assert_eq!(clust.clusters().len(), 2);
    assert_eq!(clust.cluster_labels().len(), 2);

    // Jeder aktive Beobachter gehört zu genau einem Cluster.
    let actives = active_sorted(&clust);
    assert_eq!(actives.len(), 8);
    let mut covered: Vec<usize> = clust
        .clusters()
        .iter()
        .flat_map(|c| c.iter().copied())
        .collect();
    covered.sort_unstable();
    assert_eq!(covered, actives);

    // Cluster 1: Blob bei 0.0 (obs 0,1,2,3); Cluster 2: Blob bei 10.0 (obs 4,5,6,7).
    let c1 = clust.clusters()[0].to_vec();
    let c2 = clust.clusters()[1].to_vec();
    assert!(
        c1.iter().all(|&o| o < 4),
        "Cluster 1 soll nur linke Blob-Obs enthalten: {:?}",
        c1
    );
    assert!(
        c2.iter().all(|&o| o >= 4),
        "Cluster 2 soll nur rechte Blob-Obs enthalten: {:?}",
        c2
    );

    // Beide Labels sind unterschiedlich und >= 1.
    assert_ne!(clust.cluster_labels()[0], clust.cluster_labels()[1]);
    assert!(clust.cluster_labels().iter().all(|&l| l >= 1));
}

#[test]
fn golden_initial_cutoffs_and_labels() {
    let mut clust = SdoStreamClust::new(golden_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);

    let obs_indices: Vec<_> = {
        let mut v: Vec<_> = clust
            .model()
            .stream()
            .observer_indices()
            .into_iter()
            .collect();
        v.sort_unstable();
        v
    };

    // Alle Beobachter sind aktiv (ρ=0.0).
    for &o in &obs_indices {
        assert!(
            clust.model().stream().is_active(o),
            "obs={o} sollte aktiv sein"
        );
    }

    // Graph-Cutoff für obs=0 (linke Seite): 3. nächster aktiver Nachbar.
    let gc0 = clust.graph_cutoff(0).expect("graph cutoff for obs 0");
    assert_abs_diff_eq!(gc0, 0.3, epsilon = 1e-9);

    // Graph-Cutoff für obs=4 (rechte Seite): 3. nächster aktiver Nachbar.
    let gc4 = clust.graph_cutoff(4).expect("graph cutoff for obs 4");
    assert_abs_diff_eq!(gc4, 0.3, epsilon = 1e-9);

    // Final-Cutoff mit ζ=0: nur Nachbar-Median, kein graph_cutoff-Anteil.
    let fc0 = clust.final_cutoff(0).expect("final cutoff for obs 0");
    assert_abs_diff_eq!(fc0, 0.2, epsilon = 1e-9);

    // Labels: linke Blob-Obs haben Label 1, rechte Blob-Obs haben Label 2.
    for &o in &[0, 1, 2, 3] {
        assert_eq!(clust.cluster_of(o), Some(1), "obs={o} sollte Label 1 haben");
    }
    for &o in &[4, 5, 6, 7] {
        assert_eq!(clust.cluster_of(o), Some(2), "obs={o} sollte Label 2 haben");
    }
}

#[test]
fn golden_learn_outcomes() {
    let mut clust = SdoStreamClust::new(golden_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);

    let data = vec![0.05, 0.15, 10.05, 10.15];
    let times = [0.0, 1.0, 2.0, 3.0];
    let outs = clust.learn(&data, 4, Some(&times)).unwrap();
    assert_eq!(outs.len(), 4);

    // Row 0 & 1 (linke Blob): nicht sampled, Label 1.
    assert!(!outs[0].sampled);
    assert_eq!(outs[0].label, 1);
    assert_abs_diff_eq!(outs[0].scores.absolute.unwrap(), 0.05, epsilon = 1e-6);
    assert_abs_diff_eq!(outs[0].scores.relative.unwrap(), 0.034590, epsilon = 1e-6);

    assert!(!outs[1].sampled);
    assert_eq!(outs[1].label, 1);
    assert_abs_diff_eq!(outs[1].scores.absolute.unwrap(), 0.05, epsilon = 1e-6);
    assert_abs_diff_eq!(outs[1].scores.relative.unwrap(), 0.034590, epsilon = 1e-6);

    // Row 2 & 3 (rechte Blob): sampled (Ersatz neuer Beobachter), Label 2.
    assert!(outs[2].sampled);
    assert_eq!(outs[2].label, 2);
    assert_abs_diff_eq!(outs[2].scores.absolute.unwrap(), 0.05, epsilon = 1e-6);
    assert_abs_diff_eq!(outs[2].scores.relative.unwrap(), 0.000005, epsilon = 1e-6);

    assert!(outs[3].sampled);
    assert_eq!(outs[3].label, 2);
    assert_abs_diff_eq!(outs[3].scores.absolute.unwrap(), 0.05, epsilon = 1e-6);
    assert_abs_diff_eq!(outs[3].scores.relative.unwrap(), 0.000006, epsilon = 1e-6);
}

#[test]
fn golden_clusters_after_learn() {
    let mut clust = SdoStreamClust::new(golden_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);

    let data = vec![0.05, 0.15, 10.05, 10.15];
    let times = [0.0, 1.0, 2.0, 3.0];
    let _ = clust.learn(&data, 4, Some(&times)).unwrap();

    // Nach zwei Ersatz-Operationen (obs 6, 7 ersetzt durch 8, 9) haben wir immer noch 2 Cluster.
    assert_eq!(clust.clusters().len(), 2);

    // Linke Cluster-Mitglieder unverändert: obs 0,1,2,3.
    let c1 = clust.clusters()[0].to_vec();
    assert_eq!(c1.len(), 4);
    assert!(c1.iter().all(|&o| o < 4));

    // Rechte Cluster: obs 4, 5 sind original, obs 6,7 ersetzt durch 8, 9.
    let c2 = clust.clusters()[1].to_vec();
    assert_eq!(c2.len(), 4);
    assert!(c2.contains(&4));
    assert!(c2.contains(&5));
    assert!(c2.contains(&8) || c2.contains(&9));
    assert!(!c2.contains(&6));
    assert!(!c2.contains(&7));

    // Alte Beobachter 6, 7 haben kein Cluster mehr (ersetzt).
    assert_eq!(clust.cluster_of(6), None);
    assert_eq!(clust.cluster_of(7), None);

    // Neue Beobachter 8, 9 gehören zum rechten Cluster.
    for &o in &[8, 9] {
        if clust.model().stream().has_observer(o) {
            assert_eq!(
                clust.cluster_of(o),
                Some(2),
                "neuer obs={o} sollte Label 2 haben"
            );
        }
    }
}

#[test]
fn golden_predict_scores() {
    let mut clust = SdoStreamClust::new(golden_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);

    let data = vec![0.05, 0.15, 10.05, 10.15];
    let times = [0.0, 1.0, 2.0, 3.0];
    let _ = clust.learn(&data, 4, Some(&times)).unwrap();

    // Punkte innerhalb der Blobs → niedriger Absolut-Score, niedriger Relativ-Score.
    let p0 = clust.predict(&[0.05]).unwrap();
    assert_abs_diff_eq!(p0.absolute.unwrap(), 0.05, epsilon = 1e-6);
    assert_abs_diff_eq!(p0.relative.unwrap(), 0.034590, epsilon = 1e-6);

    // Punkt in der Lücke (0.5) → höherer Score, aber kein Outlier.
    let p_gap = clust.predict(&[0.50]).unwrap();
    assert_abs_diff_eq!(p_gap.absolute.unwrap(), 0.30, epsilon = 1e-6);
    assert_abs_diff_eq!(p_gap.relative.unwrap(), 0.137539, epsilon = 1e-6);

    // Punkt weit weg (5.0) → sehr hoher Absolut-Score, relativer Score nahe 1.0.
    let p_far = clust.predict(&[5.00]).unwrap();
    assert_abs_diff_eq!(p_far.absolute.unwrap(), 4.80, epsilon = 1e-6);
    assert_abs_diff_eq!(p_far.relative.unwrap(), 0.980215, epsilon = 1e-6);

    // Punkt in der rechten Blob → niedriger Score.
    let p_right = clust.predict(&[10.05]).unwrap();
    assert_abs_diff_eq!(p_right.absolute.unwrap(), 0.05, epsilon = 1e-6);
    assert_abs_diff_eq!(p_right.relative.unwrap(), 0.000006, epsilon = 1e-6);
}
