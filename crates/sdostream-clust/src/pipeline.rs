// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Batch pipeline: stream [`sdostream::process_core`] + cluster fit and point labels.

use rand_chacha::ChaCha8Rng;
use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection};

use crate::batch::{OUTLIER_LABEL, UNASSIGNED_LABEL};
use crate::config::SdoStreamClustConfig;
use crate::model::SdoStreamClustModel;

pub use sdostream::StreamSession;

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

/// Score and cluster label per row from fresh `nearest`.
fn predict(
    model: &SdoStreamClustModel,
    config: &SdoStreamClustConfig,
    points: &[&[f64]],
    nearest: &[Vec<(ObserverIndex, f64)>],
    sampled_flags: &[bool],
    skip_obs: &[Option<ObserverIndex>],
    fit_only: bool,
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) -> Vec<(sdostream::OutlierScores, bool, i64)> {
    if fit_only {
        return sampled_flags
            .iter()
            .map(|&sampled| (sdostream::OutlierScores::EMPTY, sampled, UNASSIGNED_LABEL))
            .collect();
    }

    let run = || {
        let mode = config.stream.outlier_score_mode;
        let force_relative = config.label_outliers;
        let weight = config.fit_weighting_enabled();
        points
            .iter()
            .zip(nearest.iter())
            .zip(sampled_flags.iter())
            .zip(skip_obs.iter())
            .map(|(((&point, nearest_row), &sampled), &skip)| {
                #[cfg(feature = "profile")]
                let _guard = sdo::SectionGuard::new(ProfileSection::Predict);
                let raw = sdostream::score_for(nearest_row, &model.stream, point, force_relative);
                let fits = if weight {
                    sdostream::observer_fits(nearest_row, &model.stream)
                } else {
                    Vec::new()
                };
                let mut label = model.label_from_nearest(point, nearest_row, skip, |obs| {
                    fits.iter()
                        .find(|(o, _)| *o == obs)
                        .map(|(_, f)| *f)
                        .unwrap_or(1.0)
                });
                if force_relative && raw.relative.unwrap_or(0.0) > 0.5 {
                    label = OUTLIER_LABEL;
                }
                (raw.masked(mode), sampled, label)
            })
            .collect()
    };
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Predict, report, run)
    }
    #[cfg(not(feature = "profile"))]
    {
        run()
    }
}

/// One batch: stream core (query/sample/requery/observe) → cluster fit → predict → age.
pub fn process(
    model: &mut SdoStreamClustModel,
    config: &SdoStreamClustConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    #[cfg(feature = "profile")] mut report: Option<&mut ProfileReport>,
) -> Vec<(sdostream::OutlierScores, bool, i64)> {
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
        #[cfg(feature = "profile")]
        report.as_deref_mut(),
    );

    let batch_end = timestamps[n - 1];
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::ClustFit, &mut report, || {
            model.fit(batch_end, timestamps);
        });
    }
    #[cfg(not(feature = "profile"))]
    {
        model.fit(batch_end, timestamps);
    }

    let row_new = row_sampled_observers(&core.sampled_flags, &core.sampled);

    if !fit_only && config.needs_relative_score() {
        model.stream_mut().ensure_active_outlier_cutoffs();
    }
    let outcomes = predict(
        model,
        config,
        points,
        &core.nearest,
        &core.sampled_flags,
        &row_new,
        fit_only,
        #[cfg(feature = "profile")]
        &mut report,
    );
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Age, &mut report, || {
            model.stream.age(timestamps);
        });
    }
    #[cfg(not(feature = "profile"))]
    {
        model.stream.age(timestamps);
    }
    outcomes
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
) -> (sdostream::OutlierScores, bool, i64) {
    let outcomes = process(
        model,
        config,
        &[point],
        &[now],
        fit_only,
        rng,
        session.last_batch_end_time,
        #[cfg(feature = "profile")]
        None,
    );
    outcomes
        .into_iter()
        .next()
        .expect("process_point yields one outcome")
}
