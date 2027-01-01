// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

use rand_chacha::rand_core::SeedableRng;
use rand_chacha::ChaCha8Rng;
use sdostream::{InitialCounts, InitialModelSpec, InitialPoints, SampleRepair, StreamBatchMode};

use sdostream_clust::{
    process_point, SdoStreamClust, SdoStreamClustConfig, StreamSession, UNASSIGNED_LABEL,
};

fn fixed_initial() -> InitialModelSpec {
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

fn two_blob_config() -> SdoStreamClustConfig {
    let initial = InitialModelSpec {
        points: InitialPoints::Given(vec![0.0, 0.1, 0.2, 0.3, 10.0, 10.1, 10.2, 10.3]),
        t0: 0.0,
        counts: InitialCounts::Given(vec![8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
    };
    let mut cfg = SdoStreamClustConfig::new(8, 3, 0.0, 0, 10.0, 1, 3.0, 0.0);
    cfg.stream = cfg.stream.with_initial(initial);
    cfg
}

#[test]
fn fit_predict_returns_semantic_label() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let out = clust.fit_predict(&[0.5], 1.0).unwrap();
    assert!(out.scores.absolute.unwrap().is_finite());
    assert!(out.label >= 1, "expected semantic label, got {}", out.label);
}

#[test]
fn fit_only_returns_unassigned_label() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let cfg = clust.config().clone();
    let mut rng = ChaCha8Rng::seed_from_u64(0);
    let session = StreamSession {
        last_index: 0,
        last_batch_end_time: 0.0,
    };
    let (score, _sampled, label) = process_point(
        clust.model_mut(),
        &cfg,
        &[0.5],
        1.0,
        true,
        &mut rng,
        session,
    );
    assert_eq!(label, UNASSIGNED_LABEL);
    assert_eq!(score, sdostream::OutlierScores::EMPTY);
}

#[test]
fn learn_returns_semantic_labels() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let data = vec![0.1, 0.2, 0.3, 0.4];
    let outs = clust.learn(&data, 4, None).unwrap();
    assert_eq!(outs.len(), 4);
    for out in outs {
        assert!(out.scores.absolute.unwrap().is_finite());
        assert!(out.label >= 1, "expected semantic label, got {}", out.label);
    }
}

#[test]
fn learn_parallel_returns_semantic_labels() {
    let mut cfg = config();
    cfg.stream = cfg
        .stream
        .with_batch_mode(StreamBatchMode::Parallel { chunk_size: 2 });
    let mut clust = SdoStreamClust::new(cfg).unwrap();
    let data = vec![0.1, 0.2, 0.3, 0.4];
    let outs = clust.learn(&data, 4, None).unwrap();
    assert_eq!(outs.len(), 4);
    for out in outs {
        assert!(out.scores.absolute.unwrap().is_finite());
        assert!(out.label >= 1);
    }
}

#[test]
fn learn_parallel_candidate_and_frozen_do_not_panic() {
    for repair in [SampleRepair::Candidate, SampleRepair::Frozen] {
        let mut cfg = config();
        cfg.stream = cfg
            .stream
            .with_batch_mode(StreamBatchMode::Parallel { chunk_size: 2 })
            .with_importance_weighted_sampling(true)
            .with_sample_repair(repair);
        let mut clust = SdoStreamClust::new(cfg).unwrap();
        let data = vec![0.1, 0.2, 0.3, 0.4];
        let outs = clust.learn(&data, 4, None).unwrap();
        assert_eq!(outs.len(), 4, "{repair:?}");
        for out in outs {
            assert!(out.scores.absolute.unwrap().is_finite());
        }
    }
}

#[test]
fn point_near_blob_gets_blob_label() {
    let mut clust = SdoStreamClust::new(two_blob_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);
    let near_label = clust
        .model()
        .stream()
        .observer_indices()
        .into_iter()
        .find(|&o| {
            clust
                .model()
                .stream()
                .coords(o)
                .map(|c| c[0].abs() < 1e-9)
                .unwrap_or(false)
        })
        .and_then(|o| clust.cluster_of(o))
        .expect("near observer label");
    let far_label = clust
        .model()
        .stream()
        .observer_indices()
        .into_iter()
        .find(|&o| {
            clust
                .model()
                .stream()
                .coords(o)
                .map(|c| (c[0] - 10.0).abs() < 1e-9)
                .unwrap_or(false)
        })
        .and_then(|o| clust.cluster_of(o))
        .expect("far observer label");
    assert_ne!(near_label, far_label);

    let near_pt = clust.fit_predict(&[0.05], 1.0).unwrap();
    let far_pt = clust.fit_predict(&[10.05], 2.0).unwrap();
    assert_eq!(near_pt.label, near_label);
    assert_eq!(far_pt.label, far_label);
}

#[test]
fn learn_with_complementarity_keeps_density_cutoffs() {
    let mut clust = SdoStreamClust::new(two_blob_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);
    let data = vec![0.05, 0.15, 10.05, 10.15];
    let times = [0.0, 1.0, 2.0, 3.0];
    let _ = clust.learn(&data, 4, Some(&times)).unwrap();
    let mut saw = false;
    for obs in clust.model().stream().observer_indices() {
        if let Some(c) = clust.model().model_density(obs) {
            assert!(c.is_finite() && c > 0.0, "model_density={c}");
            saw = true;
        }
    }
    assert!(saw, "expected model_density after complementarity learn");
}

#[test]
fn learn_without_importance_weights_skips_ipw_tracking() {
    let mut cfg = two_blob_config();
    cfg.stream = cfg.stream.with_importance_weighted(false);
    let mut clust = SdoStreamClust::new(cfg).unwrap();
    let data = vec![0.05, 0.15, 10.05, 10.15];
    let times = [0.0, 1.0, 2.0, 3.0];
    let outs = clust.learn(&data, 4, Some(&times)).unwrap();
    assert_eq!(outs.len(), 4);
    for out in outs {
        assert!(out.scores.absolute.unwrap().is_finite());
        assert!(out.label >= 1 || out.label == UNASSIGNED_LABEL);
    }
}

#[test]
fn learn_sampling_only_and_observe_only() {
    let data = vec![0.05, 0.15, 10.05, 10.15];
    let times = [0.0, 1.0, 2.0, 3.0];

    // Default: sampling on, observe off.
    let cfg_default = two_blob_config();
    assert!(cfg_default.stream.importance_weighted_sampling);
    assert!(!cfg_default.stream.importance_weighted_observe);
    let mut clust = SdoStreamClust::new(cfg_default).unwrap();
    let outs = clust.learn(&data, 4, Some(&times)).unwrap();
    assert_eq!(outs.len(), 4);

    // Observe only (no IPW sampling).
    let mut cfg_obs = two_blob_config();
    cfg_obs.stream = cfg_obs.stream.with_importance_weighted_sampling(false);
    cfg_obs.stream = cfg_obs.stream.with_importance_weighted_observe(true);
    let mut clust = SdoStreamClust::new(cfg_obs).unwrap();
    let outs = clust.learn(&data, 4, Some(&times)).unwrap();
    assert_eq!(outs.len(), 4);
    for out in outs {
        assert!(out.scores.absolute.unwrap().is_finite());
    }
}

#[test]
fn complementarity_point_weight_prefers_gap_over_blob() {
    let mut clust = SdoStreamClust::new(two_blob_config()).unwrap();
    clust.model_mut().fit(0.0, &[]);
    clust.model_mut().refresh_density(0.0);
    let near = clust.model().point_complementarity_weights(
        &[&[0.05]],
        1.0,
        2.0,
        sdostream_clust::ComplementarityRatioAgg::GeometricMean,
    )[0];
    let gap = clust.model().point_complementarity_weights(
        &[&[5.0]],
        1.0,
        2.0,
        sdostream_clust::ComplementarityRatioAgg::GeometricMean,
    )[0];
    assert!(near < gap, "near={near} gap={gap}");
}

#[test]
fn invalid_complementarity_params_rejected() {
    let mut cfg = two_blob_config();
    cfg.stream = cfg.stream.with_neutral_ratio(0.0);
    let err = cfg.validate().unwrap_err();
    assert!(matches!(
        err,
        sdostream_clust::SdoStreamClustError::Stream(
            sdostream::SdoStreamError::InvalidNeutralRatio { .. }
        )
    ));
    let mut cfg = two_blob_config();
    cfg.stream = cfg.stream.with_max_weight(1.0);
    let err = cfg.validate().unwrap_err();
    assert!(matches!(
        err,
        sdostream_clust::SdoStreamClustError::Stream(
            sdostream::SdoStreamError::InvalidMaxWeight { .. }
        )
    ));
}
