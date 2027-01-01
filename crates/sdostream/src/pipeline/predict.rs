// Copyright (C) 2024-2026 Simon Konzett
// SPDX-License-Identifier: LGPL-3.0-only

//! Phase 4: predict each row's score.

use rayon::prelude::*;
use sdo::ObserverIndex;
#[cfg(feature = "profile")]
use sdo::{maybe_profile_scope, ProfileReport, ProfileSection, SectionGuard};

use crate::config::OutlierScoreMode;
use crate::model::SdoStreamModel;
use crate::search::{score, OutlierScores};

/// Predict each row's score.
pub fn predict(
    model: &mut SdoStreamModel,
    points: &[&[f64]],
    nearest: &[Vec<(ObserverIndex, f64)>],
    sampled_flags: Vec<bool>,
    fit_only: bool,
    chunk_end_time: f64,
    #[cfg(feature = "profile")] report: &mut Option<&mut ProfileReport>,
) -> Vec<(OutlierScores, bool)> {
    if fit_only {
        return sampled_flags
            .into_iter()
            .map(|sampled| (OutlierScores::EMPTY, sampled))
            .collect();
    }

    let run = || {
        model.fit(chunk_end_time);
        if model.outlier_settings().mode != OutlierScoreMode::Absolute {
            model.ensure_active_outlier_cutoffs();
        }
        let mode = model.outlier_settings().mode;
        if points.len() <= 1 {
            points
                .iter()
                .zip(nearest.iter())
                .zip(sampled_flags.into_iter())
                .map(|((&point, nearest_row), sampled)| {
                    #[cfg(feature = "profile")]
                    let _guard = SectionGuard::new(ProfileSection::Predict);
                    (score(nearest_row, model, point).masked(mode), sampled)
                })
                .collect()
        } else {
            points
                .par_iter()
                .zip(nearest.par_iter())
                .zip(sampled_flags.into_par_iter())
                .map(|((&point, nearest_row), sampled)| {
                    #[cfg(feature = "profile")]
                    let _guard = SectionGuard::new(ProfileSection::Predict);
                    (score(nearest_row, model, point).masked(mode), sampled)
                })
                .collect()
        }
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
