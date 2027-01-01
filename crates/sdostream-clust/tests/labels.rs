// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use sdostream::{InitialCounts, InitialModelSpec, InitialPoints};

use sdostream_clust::{SdoStreamClust, SdoStreamClustConfig};

fn two_blob_config() -> SdoStreamClustConfig {
    let initial = InitialModelSpec {
        points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3, 10.0, 10.1, 10.2, 10.3]),
        t0: 0.0,
        counts: InitialCounts::Given(vec![8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
    };
    {
        let mut cfg = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0);
        cfg.stream = cfg.stream.with_initial(initial);
        cfg
    }
}

#[test]
fn first_fit_assigns_novel_labels() {
    let mut clust = SdoStreamClust::new(two_blob_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);
    assert_eq!(clust.clusters().len(), 2);
    let labels = clust.cluster_labels();
    assert_eq!(labels.len(), 2);
    assert_ne!(labels[0], labels[1]);
    assert!(labels.iter().all(|&l| l >= 1));
}

#[test]
fn learn_keeps_semantic_observer_labels() {
    let mut clust = SdoStreamClust::new(two_blob_config()).unwrap();
    let data = vec![0.05, 0.15, 10.05, 10.15];
    let _ = clust.learn(&data, 4, None).unwrap();
    assert!(!clust.clusters().is_empty());
    assert_eq!(clust.clusters().len(), clust.cluster_labels().len());
    for component in clust.clusters() {
        for &obs in component {
            assert!(clust.cluster_of(obs).unwrap() >= 1);
        }
    }
}
