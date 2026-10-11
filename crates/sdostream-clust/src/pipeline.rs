//! Batch pipeline: stream [`sdostream::process_core`] + cluster fit and point labels.

use rand_chacha::ChaCha8Rng;
use sdo::ObserverIndex;

use crate::batch::UNASSIGNED_LABEL;
use crate::config::SdoStreamClustConfig;
use crate::model::SdoStreamClustModel;

pub use sdostream::{PhaseTimings, StreamSession};

/// Map successfully sampled observer indices back onto rows (order of `sampled_flags`).
fn row_sampled_observers(
    sampled_flags: &[bool],
    sampled: &[ObserverIndex],
) -> Vec<Option<ObserverIndex>> {
    let mut out = vec![None; sampled_flags.len()];
    let mut j = 0usize;
    for (i, &flag) in sampled_flags.iter().enumerate() {
        if flag {
            out[i] = sampled.get(j).copied();
            j += 1;
        }
    }
    out
}

/// Score and cluster label per row from repaired `nearest`.
fn predict(
    model: &SdoStreamClustModel,
    points: &[&[f64]],
    nearest: &[Vec<(ObserverIndex, f64)>],
    sampled_flags: &[bool],
    skip_obs: &[Option<ObserverIndex>],
    fit_only: bool,
) -> Vec<(f64, bool, i64)> {
    if fit_only {
        return sampled_flags
            .iter()
            .map(|&sampled| (0.0, sampled, UNASSIGNED_LABEL))
            .collect();
    }

    points
        .iter()
        .zip(nearest.iter())
        .zip(sampled_flags.iter())
        .zip(skip_obs.iter())
        .map(|(((&point, nearest_row), &sampled), &skip)| {
            let score = sdostream::score(nearest_row, &model.stream, point);
            let label = model.label_from_nearest(point, nearest_row, skip);
            (score, sampled, label)
        })
        .collect()
}

/// One batch: stream core (query/sample/repair/observe) → cluster fit → predict → age.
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

    let core = sdostream::process_core(
        &mut model.stream,
        &config.stream,
        points,
        timestamps,
        fit_only,
        rng,
        last_batch_end_time,
        timings.as_deref_mut(),
    );

    let batch_end = timestamps[n - 1];
    model.fit(batch_end, timestamps);

    let row_new = row_sampled_observers(&core.sampled_flags, &core.sampled);

    sdostream::with_timing(&mut timings, true, || {
        let outcomes = predict(
            model,
            points,
            &core.nearest,
            &core.sampled_flags,
            &row_new,
            fit_only,
        );
        model.stream.age(timestamps);
        outcomes
    })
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
    let outcomes = process(
        model,
        config,
        &[point],
        &[now],
        fit_only,
        rng,
        session.last_batch_end_time,
        None,
    );
    outcomes
        .into_iter()
        .next()
        .expect("process_point yields one outcome")
}
