//! Batch pipeline wrapper around [`sdostream::process`]: same stream phases, plus cluster label.

use rand_chacha::ChaCha8Rng;
use sdo::ObserverIndex;

use crate::batch::UNASSIGNED_LABEL;
use crate::config::SdoStreamClustConfig;
use crate::model::SdoStreamClustModel;

pub use sdostream::{PhaseTimings, StreamSession};

/// Stub cluster assignment. Always [`UNASSIGNED_LABEL`] until graph/DFS clustering is added.
pub fn assign_cluster_label(_model: &SdoStreamClustModel, _point: &[f64], _now: f64) -> i64 {
    UNASSIGNED_LABEL
}

/// Query kNN for each point (same as [`sdostream::query`]).
fn query(
    model: &mut SdoStreamClustModel,
    points: &[&[f64]],
    fit_only: bool,
    timings: &mut Option<&mut PhaseTimings>,
) -> Vec<Vec<(ObserverIndex, f64)>> {
    sdostream::query(&model.stream, points, fit_only, timings)
}

/// One batch of rows: SDOstream pipeline, then stub cluster labels.
pub fn process(
    model: &mut SdoStreamClustModel,
    config: &SdoStreamClustConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    mut timings: Option<&mut PhaseTimings>,
) -> Vec<(f64, bool, i64)> {
    assert_eq!(points.len(), timestamps.len());
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }

    // Warm faded active cutoff before parallel query (cache may be dirty after prior fit/replace).
    model.fit(last_batch_end_time);
    let mut nearest = query(model, points, fit_only, &mut timings);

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
