use sdostream::{InitialCounts, InitialModelSpec, InitialPoints, StreamBatchMode};

use sdostream_clust::{
    SdoStreamClust, SdoStreamClustConfig, UNASSIGNED_LABEL,
};

fn fixed_initial() -> InitialModelSpec {
    InitialModelSpec {
        points: InitialPoints::Given(vec![0.0, 1.0, 2.0, 3.0, 4.0]),
        t0: 0.0,
        counts: InitialCounts::Given(vec![10.0, 9.0, 8.0, 1.0, 0.5]),
    }
}

fn config() -> SdoStreamClustConfig {
    SdoStreamClustConfig::new(5, 3, 0.4, 0, 10.0, 1, 2, 0.6).with_initial(fixed_initial())
}

#[test]
fn fit_predict_returns_unassigned_label() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let out = clust.fit_predict(&[0.5], 1.0).unwrap();
    assert!(out.score.is_finite());
    assert_eq!(out.label, UNASSIGNED_LABEL);
}

#[test]
fn learn_returns_unassigned_labels() {
    let mut clust = SdoStreamClust::new(config()).unwrap();
    let data = vec![0.1, 0.2, 0.3, 0.4];
    let outs = clust.learn(&data, 4, None).unwrap();
    assert_eq!(outs.len(), 4);
    for out in outs {
        assert!(out.score.is_finite());
        assert_eq!(out.label, UNASSIGNED_LABEL);
    }
}

#[test]
fn learn_parallel_returns_unassigned_labels() {
    let cfg = config().with_batch_mode(StreamBatchMode::Parallel { chunk_size: 2 });
    let mut clust = SdoStreamClust::new(cfg).unwrap();
    let data = vec![0.1, 0.2, 0.3, 0.4];
    let outs = clust.learn(&data, 4, None).unwrap();
    assert_eq!(outs.len(), 4);
    for out in outs {
        assert!(out.score.is_finite());
        assert_eq!(out.label, UNASSIGNED_LABEL);
    }
}
