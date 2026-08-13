//! Batch pipeline wrapper around [`sdostream::process`]: same stream phases, plus cluster label.

use rand_chacha::ChaCha8Rng;

use crate::batch::UNASSIGNED_LABEL;
use crate::config::SdoStreamClustConfig;
use crate::model::SdoStreamClustModel;

pub use sdostream::{PhaseTimings, StreamSession};

/// Stub cluster assignment. Always [`UNASSIGNED_LABEL`] until point→cluster wiring is added.
pub fn assign_cluster_label(_model: &SdoStreamClustModel, _point: &[f64], _now: f64) -> i64 {
    UNASSIGNED_LABEL
}

/// One batch of rows: SDOstream pipeline, refresh observer clusters, then stub labels.
pub fn process(
    model: &mut SdoStreamClustModel,
    config: &SdoStreamClustConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    timings: Option<&mut PhaseTimings>,
) -> Vec<(f64, bool, i64)> {
    assert_eq!(points.len(), timestamps.len());
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }

    let outcomes = sdostream::process(
        &mut model.stream,
        &config.stream,
        points,
        timestamps,
        fit_only,
        rng,
        last_batch_end_time,
        timings,
    );

    let batch_end = timestamps
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    model.fit(batch_end, timestamps);

    outcomes
        .into_iter()
        .zip(points.iter().zip(timestamps.iter()))
        .map(|((score, sampled), (&point, &now))| {
            let label = assign_cluster_label(model, point, now);
            (score, sampled, label)
        })
        .collect()
}

/// Single row via [`process`] (incremental).
pub fn process_point(
    model: &mut SdoStreamClustModel,
    config: &SdoStreamClustConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    session: StreamSession,
) -> (f64, bool, i64) {
    let mut outcomes = process(
        model,
        config,
        &[point],
        &[now],
        fit_only,
        rng,
        session.last_batch_end_time,
        None,
    );
    outcomes.pop().unwrap_or((0.0, false, UNASSIGNED_LABEL))
}
