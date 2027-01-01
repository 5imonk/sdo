// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Phase 5 + entry points: `process` (full batch) and `process_point` (single row).

use rand_chacha::ChaCha8Rng;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection};

use crate::config::SdoStreamConfig;
use crate::model::{OutlierSettings, SdoStreamModel};
use crate::pipeline::core::process_core;
use crate::pipeline::predict::predict;
use crate::search::OutlierScores;

/// Session state for batch timing and row index.
#[derive(Debug, Clone, Copy)]
pub struct StreamSession {
    pub last_index: i64,
    pub last_batch_end_time: f64,
}

impl StreamSession {
    pub fn advance(&mut self, last_time: f64, n_rows: usize) {
        self.last_batch_end_time = last_time;
        self.last_index += n_rows as i64;
    }

    pub fn advance_point(&mut self, now: f64) {
        self.advance(now, 1);
    }
}

/// One batch of rows: query → sample/replace → observe → fit → predict → age.
pub fn process(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    points: &[&[f64]],
    timestamps: &[f64],
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    last_batch_end_time: f64,
    #[cfg(feature = "profile")] mut report: Option<&mut ProfileReport>,
) -> Vec<(OutlierScores, bool)> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    model.set_outlier_settings(OutlierSettings::from_config(config));
    let core = process_core(
        model,
        config,
        points,
        timestamps,
        fit_only,
        rng,
        last_batch_end_time,
        #[cfg(feature = "profile")]
        report.as_deref_mut(),
    );
    let outcomes = predict(
        model,
        points,
        &core.nearest,
        core.sampled_flags,
        fit_only,
        timestamps[n - 1],
        #[cfg(feature = "profile")]
        &mut report,
    );
    #[cfg(feature = "profile")]
    {
        maybe_profile_scope(ProfileSection::Age, &mut report, || {
            model.age(timestamps);
        });
    }
    #[cfg(not(feature = "profile"))]
    {
        model.age(timestamps);
    }
    outcomes
}

/// Single row via `process` (incremental).
pub fn process_point(
    model: &mut SdoStreamModel,
    config: &SdoStreamConfig,
    point: &[f64],
    now: f64,
    fit_only: bool,
    rng: &mut ChaCha8Rng,
    session: StreamSession,
) -> (OutlierScores, bool) {
    let mut outcomes = process(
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
    outcomes.pop().unwrap_or((OutlierScores::EMPTY, false))
}
