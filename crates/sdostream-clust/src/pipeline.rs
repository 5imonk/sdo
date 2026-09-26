//! Batch pipeline mirroring [`sdostream::process`], plus cluster fit and point labels.
//!
//! Order: query → a-priori IPW weights → sample → repair → observe(+w) → cluster fit →
//! predict → age.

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

/// Score and cluster label per row from repaired `nearest` (active cutoff already warm).
fn predict(
    model: &SdoStreamClustModel,
    points: &[&[f64]],
    nearest: &[Vec<(ObserverIndex, f64)>],
    sampled_flags: &[bool],
    skip_obs: &[Option<ObserverIndex>],
    fit_only: bool,
) -> Vec<(f64, bool, i64)> {
    debug_assert_eq!(points.len(), nearest.len());
    debug_assert_eq!(points.len(), sampled_flags.len());
    debug_assert_eq!(points.len(), skip_obs.len());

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

/// One batch: query → prior/IPW → sample → repair → observe(+w) → cluster fit → predict → age.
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

    // Warm faded active cutoff before parallel query.
    model.stream.fit(last_batch_end_time);
    let mut nearest = sdostream::query(&model.stream, points, fit_only, &mut timings);

    // A-priori labels from pre-repair nearest; IPW weights for sampling and observe.
    let use_ipw = config.importance_weighted && !fit_only;
    let weights = if use_ipw {
        let (_priors, weights) = model.prior_labels_and_weights(&nearest, timestamps);
        Some(weights)
    } else {
        None
    };

    let mut sampled_flags = sdostream::mask(
        &config.stream,
        timestamps,
        last_batch_end_time,
        weights.as_deref(),
        rng,
        &mut timings,
    );
    let n_sample = sampled_flags.iter().filter(|&&b| b).count();

    let sampled = if n_sample == 0 {
        Vec::new()
    } else {
        let mut worst_q =
            sdostream::queue(&model.stream, timestamps[n - 1], n_sample, &mut timings);
        sdostream::with_timing(&mut timings, true, || {
            sdostream::sample(
                &mut model.stream,
                points,
                timestamps,
                &mut sampled_flags,
                &mut worst_q,
            )
        })
    };

    sdostream::with_timing(&mut timings, true, || {
        sdostream::update(&mut nearest, &model.stream, points, &sampled);
    });

    sdostream::observe(
        &mut model.stream,
        &nearest,
        points,
        timestamps,
        fit_only,
        weights.as_deref(),
        &mut timings,
    );

    let batch_end = timestamps[n - 1];
    model.fit(batch_end, timestamps);

    let row_new = row_sampled_observers(&sampled_flags, &sampled);

    sdostream::with_timing(&mut timings, true, || {
        let outcomes = predict(model, points, &nearest, &sampled_flags, &row_new, fit_only);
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
